//! Past broadcasts and clips: a seekable player for recorded HLS, with the broadcast's chat replayed beside it.

use crate::system::i18n::{t, tf};
use crate::player::player_view::{self as pv, EqPanel, Overlay};
use crate::root::{Root, Route};
use crate::player::vod_history::{self, VodProgress};
use crate::{
    ui::images, player::media_controls, player::player_prefs, player::popout, system::rt, account::session, pages::settings, ui::theme, ui, ui::widgets,
};
use gpui::{
    AnyElement, AnyWindowHandle, App, ClickEvent, Context, CursorStyle, ElementId, Entity,
    FocusHandle, FontWeight, IntoElement, KeyDownEvent, MouseButton, ObjectFit, ParentElement,
    Render, ScrollHandle, SharedString, Styled, Subscription, WeakEntity, Window, div, img,
    prelude::*, px, relative,
};
use gpui_component::slider::{SliderEvent, SliderState};
use kciktv_core::chat::events::ContentPart;
use kciktv_player::{AudioOutput, Event, Options, Player, State};
use std::collections::{HashSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// What to play.
#[derive(Clone, Debug, PartialEq)]
pub enum VodTarget {
    /// A past broadcast by its video uuid (`/videos/{uuid}`), with the channel it belongs to.
    Video { uuid: String, channel_slug: String },
    /// A clip by its id.
    Clip { id: String, channel_slug: String },
}

use crate::player::watch::PICTURE_AWAY_AFTER;

const SKIP: f64 = 10.0;
/// Chat lines kept on screen.
const CHAT_KEEP: usize = 200;
/// How often the place in a past broadcast is saved.
const SAVE_EVERY: Duration = Duration::from_secs(5);
/// How long a seek's target stands in for the position (until the player catches up).
const SEEK_HOLD: Duration = Duration::from_millis(700);

static START_AT: std::sync::Mutex<Option<(String, f64)>> = std::sync::Mutex::new(None);

/// Opens video `uuid` at `seconds` (the next page for it starts there instead of where it was left).
pub fn open_at(
    root: &WeakEntity<Root>,
    uuid: String,
    channel_slug: String,
    seconds: f64,
    cx: &mut App,
) {
    *START_AT.lock().unwrap_or_else(|e| e.into_inner()) = Some((uuid.clone(), seconds));
    crate::root::go(
        root,
        Route::Vod(VodTarget::Video { uuid, channel_slug }),
        cx,
    );
}

fn take_start_at(uuid: &str) -> Option<f64> {
    let mut slot = START_AT.lock().unwrap_or_else(|e| e.into_inner());
    if slot
        .as_ref()
        .is_some_and(|(id, _)| id.eq_ignore_ascii_case(uuid))
    {
        return slot.take().map(|(_, at)| at);
    }
    None
}

/// The header's facts and the address to play.
#[derive(Clone, Debug, Default)]
struct VodInfo {
    title: String,
    channel_name: String,
    channel_slug: String,
    avatar: String,
    category: String,
    /// `2026-12-22 · 2 days ago`.
    date: String,
    views: Option<i64>,
    duration: Option<f64>,
    master_url: String,
    /// The channel id chat history is asked with.
    channel_id: Option<i64>,
    /// When the recording's first frame was broadcast (ms since the epoch), for the chat replay.
    started_at_ms: Option<i64>,
    clip: bool,
    /// A clip's id, the broadcast it was cut from, and where in it.
    clip_id: String,
    livestream_id: Option<i64>,
    vod_starts_at: Option<i64>,
    thumbnail: String,
    mature: bool,
    verified: bool,
    /// The channel's subscriber badges: (months, image).
    sub_badges: Vec<(i64, String)>,
}

fn parse_time(value: &str) -> Option<i64> {
    let mut text = value.trim().replace(' ', "T");
    if !text.ends_with('Z') && !text.contains('+') {
        text.push('Z');
    }
    kciktv_core::format::parse_iso_millis(&text).filter(|ms| *ms > 0)
}

fn date_line(iso: Option<&str>) -> String {
    let Some(iso) = iso.filter(|s| s.len() >= 10) else {
        return String::new();
    };
    let day = &iso[..10];
    match parse_time(iso)
        .map(|ms| kciktv_core::format::relative_time(kciktv_core::format::now_ms(), ms))
    {
        Some(ago) => format!("{day} · {}", crate::ui::cards::ago_text(ago)),
        None => day.to_string(),
    }
}

async fn resolve(target: VodTarget) -> anyhow::Result<VodInfo> {
    let api = rt::api();
    match target {
        VodTarget::Video { uuid, channel_slug } => {
            let playback = api.stream_playback(&uuid).await?;
            let master = playback
                .url(false)
                .map(str::to_string)
                .ok_or_else(|| anyhow::anyhow!("Kick gave no playable address for this video"))?;
            let session = playback.video_session.clone().unwrap_or_default();
            let mut info = VodInfo {
                title: session.video_title.clone().unwrap_or_default(),
                channel_name: session
                    .video_series
                    .clone()
                    .unwrap_or_else(|| channel_slug.clone()),
                channel_slug: channel_slug.clone(),
                duration: session
                    .video_duration_seconds
                    .filter(|d| *d > 0)
                    .map(|d| d as f64),
                master_url: master,
                started_at_ms: kciktv_core::format::uuid_v7_timestamp_ms(&uuid),
                ..Default::default()
            };
            if !channel_slug.is_empty() {
                if let Ok(channel) = api.channel(&channel_slug).await {
                    info.channel_name = channel.username().to_string();
                    info.avatar = channel.effective_profile_pic_url();
                    info.channel_id = Some(channel.id);
                    info.verified = channel.verified.unwrap_or(false);
                    info.sub_badges = sub_badges(&channel);
                    if let Ok(Some(video)) = api.web_channel_video(channel.id, &uuid).await {
                        if let Some(title) = video.title.filter(|t| !t.is_empty()) {
                            info.title = title;
                        }
                        info.category = video.category.map(|c| c.name).unwrap_or_default();
                        info.date = date_line(video.start_time.as_deref());
                        if let Some(at) = video.start_time.as_deref().and_then(parse_time) {
                            info.started_at_ms = Some(at);
                        }
                        if let Some(d) = video.duration.filter(|d| *d > 0) {
                            // Seconds on web.kick.com.
                            info.duration.get_or_insert(d as f64);
                        }
                        if let Some(src) = video
                            .thumbnail
                            .and_then(|t| t.src)
                            .filter(|s| !s.is_empty())
                        {
                            info.thumbnail = src;
                        }
                    }
                }
            }
            Ok(info)
        }
        VodTarget::Clip { id, channel_slug } => {
            let clip = api.clip_play(&id).await?;
            let url = clip
                .playback_url()
                .map(str::to_string)
                .ok_or_else(|| anyhow::anyhow!("This clip has no video"))?;
            let channel = clip.channel.clone().unwrap_or_default();
            Ok(VodInfo {
                title: clip.title.clone().unwrap_or_default(),
                channel_name: channel
                    .username
                    .clone()
                    .unwrap_or_else(|| channel_slug.clone()),
                channel_slug: channel
                    .slug
                    .clone()
                    .filter(|s| !s.is_empty())
                    .unwrap_or(channel_slug),
                avatar: channel.profile_picture.clone().filter(|p| !p.is_empty()).unwrap_or_else(|| {
                    kciktv_core::format::default_avatar_url(channel.username.as_deref().unwrap_or_default())
                }),
                category: clip
                    .category
                    .as_ref()
                    .and_then(|c| c.name.clone())
                    .unwrap_or_default(),
                date: date_line(clip.created_at.as_deref()),
                views: Some(clip.view_count()),
                duration: clip.duration.filter(|d| *d > 0).map(|d| d as f64),
                master_url: url,
                channel_id: clip.channel_id.or(channel.id),
                started_at_ms: clip.started_at.as_deref().and_then(parse_time),
                clip: true,
                clip_id: clip.id.clone(),
                livestream_id: clip.livestream_id.filter(|id| *id > 0),
                vod_starts_at: clip.vod_starts_at.filter(|s| *s >= 0),
                thumbnail: clip.thumbnail_url.clone().unwrap_or_default(),
                mature: clip.is_mature.unwrap_or(false),
                ..Default::default()
            })
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Phase {
    Loading,
    /// A clip marked 18+: asks first.
    Mature,
    Ready,
    Failed(String),
}

/// One replayed chat line.
#[derive(Clone)]
struct ReplayLine {
    at_ms: i64,
    name: String,
    /// Badge kinds with their counts (months, gifts).
    badges: Vec<(String, Option<i64>)>,
    color: Option<String>,
    parts: Vec<ContentPart>,
}

/// The chat of the broadcast as it was at the player's position, fetched a few seconds ahead.
#[derive(Default)]
struct Replay {
    /// Fetched, not shown yet (oldest first).
    ahead: VecDeque<ReplayLine>,
    shown: VecDeque<ReplayLine>,
    seen: HashSet<String>,
    /// Broadcast time the next fetch starts at.
    next_ms: Option<i64>,
    busy: bool,
    /// Bumped on seeks, so a fetch for the old place is dropped.
    serial: u64,
    /// The last broadcast time shown up to.
    shown_to_ms: i64,
    /// No fetch before this (at most one a second; longer after a failure).
    wait_until: Option<Instant>,
}

/// How long a clicked card's picture takes to fly to the stage.
const FLIGHT_MS: f32 = 460.;

/// Notes the window bounds of the element it is laid over (`cell`).
fn bounds_probe(cell: Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>>) -> impl IntoElement {
    gpui::canvas(move |bounds, _, _| cell.set(Some(bounds)), |_, _, _, _| {})
        .absolute()
        .inset_0()
}

pub struct VodPage {
    /// The clicked card's picture flying to the stage (then the stage's poster until the video shows).
    flight: Option<crate::ui::cards::Flight>,
    stage_at: Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>>,
    page_at: Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>>,
    me: WeakEntity<VodPage>,
    root: WeakEntity<Root>,
    target: VodTarget,
    info: VodInfo,
    phase: Phase,
    player: Option<Player>,
    picture_ready: bool,
    buffering: bool,
    ended: bool,
    generation: u64,
    /// The ladder the master offers (best first) and the chosen limit (0: best).
    heights: Vec<i32>,
    /// Each of those heights with its frame rate.
    rates: Vec<(i32, f32)>,
    max_height: i32,
    /// Seconds to seek to once the input is open (after a quality change).
    pending_seek: Option<f64>,
    /// Where the seek bar is being dragged to (0-1).
    seek_drag: Option<f32>,
    /// The last seek asked for, shown until the player gets there.
    seeking_to: Option<(f64, Instant)>,
    overlay: Overlay,
    bar_hovered: bool,
    fullscreen: bool,
    fullscreen_since: Instant,
    show_chat: bool,
    show_stats: bool,
    /// The automatic caption on screen.
    caption: Option<SharedString>,
    fps: pv::FpsMeter,
    replay: Replay,
    /// The chat replay loop running (a reload starts a new one).
    chat_loop: u64,
    muted: bool,
    volume: f32,
    volume_slider: Entity<SliderState>,
    focus: FocusHandle,
    id: u64,
    hwnd: isize,
    /// The sound only (the smallest rendition, its picture not decoded).
    audio_only: bool,
    /// The main window is minimized and nothing else shows the picture: it is not decoded, the sound plays on.
    out_of_sight: bool,
    /// Since when the window has been minimized with the picture nowhere else.
    minimized_since: Option<Instant>,
    popped: Option<AnyWindowHandle>,
    eq_panel: Option<Entity<EqPanel>>,
    /// The captions panel (the CC button's right click, the settings menu's Captions).
    captions_panel: Option<Entity<crate::player::captions_panel::CaptionsPanel>>,
    note: Option<(SharedString, Instant)>,
    /// The second of the video the time was last drawn for.
    clock_second: i64,
    /// Bumped per click: a pending single-click pause is dropped when a second click comes.
    click_serial: u64,
    /// The mouse went down on the picture itself (a click there may pause).
    pressed: bool,
    last_saved: Instant,
    /// A clip download going on: the bytes so far and in all (0: not known).
    download: Option<Arc<(AtomicU64, AtomicU64)>>,
    /// The end was just reached (emitted as [`VodEvent::Ended`] after the events are read).
    ended_now: bool,
    /// The mouse is over the volume (its slider is open).
    volume_open: bool,
    /// Where the mouse is over the seek bar (0-1).
    seek_hover: Option<f32>,
    /// The recording's folder, for the stills over the seek bar (VODs only).
    stills: Option<String>,
    /// Laid out as a page (picture, header, the channel's About under it, scrolling); off when embedded.
    page_layout: bool,
    column_scroll: ScrollHandle,
    about: Option<Entity<crate::player::watch_about::ChannelAbout>>,
    /// The "create a clip" dialog over the page (past broadcasts), and the watch on its closing.
    clip_maker: Option<(Entity<crate::player::clip_maker::ClipMaker>, Subscription)>,
    /// Opens the pop-out when the main window is minimized (and closes it when it comes back).
    auto_pop: popout::AutoPop,
    _subscriptions: Vec<Subscription>,
}

/// What the page tells whoever embeds it (`cx.subscribe(&page, ...)`).
#[derive(Clone, Debug, PartialEq)]
pub enum VodEvent {
    /// Played to the end (once per time it gets there).
    Ended,
}

impl gpui::EventEmitter<VodEvent> for VodPage {}

impl VodPage {
    pub fn new(
        target: VodTarget,
        root: WeakEntity<Root>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let saved = settings::get();
        let volume_slider = pv::volume_state(cx);
        let subscription = cx.subscribe(
            &volume_slider,
            |this: &mut VodPage, _, event: &SliderEvent, cx| {
                let SliderEvent::Change(value) = event;
                this.apply_volume(value.end() / 100., cx);
            },
        );
        let focus = cx.focus_handle();
        window.focus(&focus);
        let mut this = VodPage {
            me: cx.entity().downgrade(),
            root,
            target,
            info: VodInfo::default(),
            phase: Phase::Loading,
            player: None,
            picture_ready: false,
            buffering: false,
            ended: false,
            generation: 0,
            heights: Vec::new(),
            rates: Vec::new(),
            max_height: saved.max_height,
            pending_seek: None,
            seek_drag: None,
            seeking_to: None,
            overlay: Overlay::default(),
            bar_hovered: false,
            fullscreen: false,
            fullscreen_since: Instant::now(),
            show_chat: true,
            show_stats: false,
            caption: None,
            fps: Default::default(),
            replay: Replay::default(),
            chat_loop: 0,
            muted: saved.muted,
            volume: saved.volume,
            volume_slider,
            focus,
            id: cx.entity_id().as_u64(),
            hwnd: media_controls::native_handle(window),
            audio_only: false,
            out_of_sight: false,
            minimized_since: None,
            popped: None,
            eq_panel: None,
            captions_panel: None,
            note: None,
            clock_second: -1,
            click_serial: 0,
            pressed: false,
            last_saved: Instant::now(),
            download: None,
            ended_now: false,
            volume_open: false,
            seek_hover: None,
            stills: None,
            page_layout: true,
            flight: crate::ui::cards::take_flight(),
            stage_at: Default::default(),
            page_at: Default::default(),
            column_scroll: ScrollHandle::new(),
            about: None,
            clip_maker: None,
            auto_pop: popout::AutoPop::default(),
            _subscriptions: vec![
                subscription,
                cx.on_release(|_, cx| crate::player::seek_thumbs::clear(cx)),
            ],
        };
        this.load(cx);
        this
    }

    /// Inside another page (the clip feed): the player and header fill the box given, nothing under them.
    pub fn set_embedded(&mut self) {
        self.page_layout = false;
        self.flight = None;
        // The host shows the chat replay itself (`replay_list`), so the picture keeps the width.
        self.show_chat = false;
    }

    pub fn target(&self) -> &VodTarget {
        &self.target
    }

    /// What Discord's Rich Presence shows for the video; none until it plays.
    pub fn presence(&self) -> Option<crate::system::discord::Video> {
        if self.player.is_none() || self.phase != Phase::Ready {
            return None;
        }
        let url = match &self.target {
            VodTarget::Video { uuid, channel_slug } => {
                format!("https://kick.com/{channel_slug}/videos/{uuid}")
            }
            VodTarget::Clip { id, channel_slug } => {
                format!("https://kick.com/{channel_slug}/clips/{id}")
            }
        };
        Some(crate::system::discord::Video {
            clip: self.info.clip,
            url,
            title: self.info.title.clone(),
            channel_name: self.info.channel_name.clone(),
            avatar: self.info.avatar.clone(),
            category: self.info.category.clone(),
            thumbnail: self.info.thumbnail.clone(),
            position: self.position(),
            duration: self.info.duration,
            paused: self.is_paused() || self.ended,
        })
    }

    /// The video or clip played to its end (it stays on its last frame until played again).
    #[allow(dead_code)]
    pub fn is_ended(&self) -> bool {
        self.ended
    }

    pub fn set_popped(&mut self, window: Option<AnyWindowHandle>, cx: &mut Context<Self>) {
        self.popped = window;
        cx.notify();
    }

    /// What the pop-out window draws.
    pub fn popout_view(&self) -> popout::View {
        let note = match &self.phase {
            Phase::Failed(m) => Some(m.clone()),
            Phase::Mature => Some(t("mature_content_warning").to_string()),
            _ if self.audio_only => Some(t("quality_audio_only").to_string()),
            _ if self.ended => Some(t("player_the_end").to_string()),
            _ => None,
        };
        let texture = pv::texture(self.player.as_ref()).filter(|_| self.picture_ready);
        let title = if self.info.title.is_empty() {
            self.info.channel_name.clone()
        } else {
            self.info.title.clone()
        };
        popout::View {
            texture,
            title,
            paused: self.is_paused(),
            note,
            muted: self.muted,
            audio_only: self.audio_only,
            behind_live: None,
            caption: self.caption.clone(),
        }
    }

    /// Sound only on or off (the pop-out's button).
    pub fn toggle_audio_only(&mut self, cx: &mut Context<Self>) {
        let on = !self.audio_only;
        self.set_audio_only(on, cx);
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
            let handle = popout::open(popout::Source::Vod(me.clone()), root, cx);
            let _ = me.update(cx, |page, cx| {
                page.popped = handle;
                cx.notify();
            });
        });
    }

    fn show_note(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.note = Some((text.into(), Instant::now() + Duration::from_secs(3)));
        cx.notify();
    }

    /// The video's uuid (past broadcasts only).
    fn uuid(&self) -> Option<&str> {
        match &self.target {
            VodTarget::Video { uuid, .. } => Some(uuid),
            VodTarget::Clip { .. } => None,
        }
    }

    /// Saves where a past broadcast is; `store_now` writes the file now (ended or left), not only memory.
    fn save_progress(&mut self, store_now: bool) {
        let Some(uuid) = self.uuid().map(str::to_string) else {
            return;
        };
        if self.player.is_none() || !self.picture_ready && !self.audio_only {
            return;
        }
        self.last_saved = Instant::now();
        let position = if self.ended {
            self.duration().unwrap_or(0.)
        } else {
            self.position()
        };
        vod_history::record(
            VodProgress {
                uuid,
                channel_slug: self.info.channel_slug.clone(),
                channel_name: self.info.channel_name.clone(),
                title: self.info.title.clone(),
                thumbnail: self.info.thumbnail.clone(),
                position,
                duration: self.duration().unwrap_or(0.),
                updated_ms: 0,
            },
            store_now,
        );
    }

    /// Every 100 ms while a player is on.
    fn tick(&mut self, cx: &mut Context<Self>) {
        pv::follow_effects(self.player.as_ref());
        // Unseen (minimized, in the tray), captions stop asking: the speech model goes after its idle time.
        let seen = crate::system::background::visible() || self.popped.is_some();
        if crate::player::captions::follow(self.player.as_ref().filter(|_| seen), None) {
            cx.notify();
        }
        if self.caption.is_some() && !player_prefs::get().captions {
            self.caption = None;
            cx.notify();
        }
        if let Some(player) = &self.player {
            let speed = player_prefs::get().speed;
            if (player.speed() - speed).abs() > 1e-3 {
                player.set_speed(speed);
            }
        }
        if self.last_saved.elapsed() > SAVE_EVERY && !self.is_paused() {
            self.save_progress(false);
        }
        // Paused: what was kept in memory goes to the file (nothing to write when it already did).
        if self.is_paused() {
            vod_history::flush();
        }
        if self.player.is_some() && self.phase == Phase::Ready {
            let subtitle = if self.info.title.is_empty() {
                "KCIKTV".to_string()
            } else {
                self.info.title.clone()
            };
            let paused = self.is_paused() || self.ended;
            media_controls::show(
                self.id,
                self.hwnd,
                &self.info.channel_name,
                &subtitle,
                !paused,
            );
            for press in media_controls::presses(self.id) {
                match press {
                    media_controls::Press::Play if paused => self.toggle_pause(cx),
                    media_controls::Press::Pause if !paused => self.toggle_pause(cx),
                    media_controls::Press::Stop => {
                        if let Some(player) = &self.player {
                            player.pause();
                        }
                    }
                    _ => {}
                }
            }
        }
        if let Some(handle) = self.popped {
            if !popout::is_open(&handle, cx) {
                self.popped = None;
                cx.notify();
            }
        }
        // Automatic pop-out: the main window was minimized while the video plays, or came back.
        let playing = self.phase == Phase::Ready
            && self.picture_ready
            && !self.is_paused()
            && !self.ended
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
        self.follow_sight();
        if self.download.is_some() {
            // The download button shows the progress.
            cx.notify();
        }
        if self
            .note
            .as_ref()
            .is_some_and(|(_, until)| Instant::now() > *until)
        {
            self.note = None;
            cx.notify();
        }
        // A seek shows its target (and the spinner) only briefly; then the player's own state rules.
        if self.seeking_to.is_some() && !self.seeking() {
            self.seeking_to = None;
            cx.notify();
        }
        // The page is redrawn with each new frame; without one (sound only, popped out) the time still moves.
        let second = self.position() as i64;
        if second != self.clock_second {
            self.clock_second = second;
            cx.notify();
        }
    }

    /// Minimized with the picture nowhere else (the pop-out), it stops being decoded after a moment; back in
    /// sight, it returns from the next key frame. The sound plays on throughout.
    fn follow_sight(&mut self) {
        let minimized = popout::minimized(self.hwnd) && self.popped.is_none();
        if !minimized {
            self.minimized_since = None;
        } else if self.minimized_since.is_none() {
            self.minimized_since = Some(Instant::now());
        }
        let away = self
            .minimized_since
            .is_some_and(|at| at.elapsed() >= PICTURE_AWAY_AFTER);
        if away == self.out_of_sight {
            return;
        }
        self.out_of_sight = away;
        if let Some(player) = self.player.as_ref().filter(|_| !self.audio_only) {
            player.set_picture(!away);
            if !away {
                // Until the next key frame (its first picture).
                self.picture_ready = false;
            }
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
        let name = if self.info.channel_slug.is_empty() {
            "kciktv".to_string()
        } else {
            self.info.channel_slug.clone()
        };
        let task = cx
            .background_executor()
            .spawn(async move { pv::save_screenshot(surface, &name) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |page, cx| match result {
                Ok((path, bytes)) => {
                    pv::copy_png(bytes, cx);
                    page.show_note(pv::screenshot_note(Ok(&path)), cx);
                }
                Err(e) => page.show_note(pv::screenshot_note(Err(&e)), cx),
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
                let _ = me.update(cx, |page, cx| {
                    page.captions_panel = None;
                    cx.notify();
                });
            });
            let panel = if settings {
                let me = self.me.clone();
                let source: crate::player::captions_panel::SettingsSource = Rc::new(move |window, cx| {
                    me.upgrade()
                        .map(|page| page.read(cx).panel_settings(window))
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
                let _ = me.update(cx, |page, cx| {
                    page.eq_panel = None;
                    cx.notify();
                });
            });
            self.eq_panel = Some(cx.new(|cx| EqPanel::new(on_close, cx)));
        }
        cx.notify();
    }

    fn set_audio_only(&mut self, on: bool, cx: &mut Context<Self>) {
        self.audio_only = on;
        let at = self.position();
        self.start(Some(at), cx);
    }

    /// The whole broadcast a clip was cut from, at the clip's place.
    fn watch_full_vod(&mut self, cx: &mut Context<Self>) {
        let (Some(livestream_id), slug) = (self.info.livestream_id, self.info.channel_slug.clone())
        else {
            return;
        };
        let at = self.info.vod_starts_at.unwrap_or(0) as f64;
        self.show_note(t("player_finding_broadcast"), cx);
        let lookup = rt::spawn({
            let slug = slug.clone();
            async move {
                rt::api()
                    .broadcast_video_id(&slug, livestream_id, false)
                    .await
            }
        });
        cx.spawn(async move |this, cx| {
            let result = lookup.await;
            let _ = this.update(cx, |page, cx| match result {
                Some(Ok(Some(uuid))) => open_at(&page.root, uuid, slug, at, cx),
                Some(Err(e)) => page.show_note(tf("player_broadcast_failed", &[&e]), cx),
                _ => page.show_note(t("player_broadcast_gone"), cx),
            });
        })
        .detach();
    }

    /// Saves the clip as MP4 in `Downloads/KCIKTV` (signed in only), showing the progress.
    fn download_clip(&mut self, cx: &mut Context<Self>) {
        if self.download.is_some() || self.info.clip_id.is_empty() {
            return;
        }
        if !session::signed_in() {
            self.show_note(t("player_sign_in_to_download"), cx);
            return;
        }
        let progress = Arc::new((AtomicU64::new(0), AtomicU64::new(0)));
        self.download = Some(progress.clone());
        let clip_id = self.info.clip_id.clone();
        let title = if self.info.title.is_empty() {
            clip_id.clone()
        } else {
            self.info.title.clone()
        };
        let address = rt::spawn({
            let clip_id = clip_id.clone();
            async move { rt::api().clip_download_url(&clip_id).await }
        });
        cx.spawn(async move |this, cx| {
            let result = match address.await {
                Some(Ok(url)) => {
                    let saving = cx
                        .background_executor()
                        .spawn(async move { save_download(&url, &title, &clip_id, &progress) });
                    saving.await
                }
                Some(Err(e)) => Err(anyhow::anyhow!("{e}")),
                None => Err(anyhow::anyhow!("no reply")),
            };
            let _ = this.update(cx, |page, cx| {
                page.download = None;
                match result {
                    Ok(path) => page.show_note(tf("player_download_saved", &[&path.display()]), cx),
                    Err(e) => {
                        log::warn!("clip download: {e:#}");
                        page.show_note(t("download_failed"), cx)
                    }
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Opens the clip dialog at the picture's place in a past broadcast (signed in), pausing the video meanwhile.
    fn open_clip_maker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.clip_maker.is_some() {
            return;
        }
        if !session::signed_in() {
            self.show_note(t("clip_login_required"), cx);
            return;
        }
        let Some(uuid) = self
            .uuid()
            .map(str::to_string)
            .filter(|_| self.phase == Phase::Ready)
        else {
            return;
        };
        if self.fullscreen {
            self.set_fullscreen(false, window, cx);
        }
        let target = crate::player::clip_maker::ClipTarget {
            channel_slug: self.info.channel_slug.clone(),
            channel_name: self.info.channel_name.clone(),
            title: self.info.title.clone(),
            rewound: None,
            video: Some((uuid, self.position())),
            volume: self.volume,
        };
        let root = self.root.clone();
        let maker = cx.new(|cx| crate::player::clip_maker::ClipMaker::new(target, root, window, cx));
        let closed = cx.subscribe_in(
            &maker,
            window,
            |page, _, _: &crate::player::clip_maker::ClipMakerEvent, window, cx| {
                page.close_clip_maker(window, cx)
            },
        );
        if let Some(player) = self.player.as_ref().filter(|p| !p.is_paused()) {
            player.pause();
        }
        self.clip_maker = Some((maker, closed));
        cx.notify();
    }

    fn close_clip_maker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.clip_maker.take().is_some() {
            window.focus(&self.focus);
            cx.notify();
        }
    }

    fn accept_mature(&mut self, cx: &mut Context<Self>) {
        pv::allow_mature(&self.info.clip_id);
        self.start(None, cx);
        self.follow_chat(cx);
    }

    /// The page fills the window (no sidebar or top bar).
    pub fn is_fullscreen(&self) -> bool {
        self.fullscreen
    }

    /// The window left this page while in full screen.
    pub fn leave_fullscreen(&mut self) {
        self.fullscreen = false;
    }

    /// Playing (not paused, not at its end): leaving the page keeps it going in the mini player.
    pub fn keeps_playing(&self) -> bool {
        self.phase == Phase::Ready
            && self.player.is_some()
            && !self.ended
            && !self.is_paused()
            && self.page_layout
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        self.stop_player();
        self.phase = Phase::Loading;
        let fetch = rt::spawn(resolve(self.target.clone()));
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |page, cx| {
                if page.generation != generation {
                    return;
                }
                match result {
                    Some(Ok(info)) => {
                        page.info = info;
                        page.replay = Replay::default();
                        if page.info.mature && !pv::mature_allowed(&page.info.clip_id) {
                            page.phase = Phase::Mature;
                        } else {
                            // Where it was left (or where a clip's "Watch full VOD" points).
                            let at = page.uuid().and_then(|uuid| {
                                take_start_at(uuid).or_else(|| vod_history::resume_at(uuid))
                            });
                            if let Some(at) = at {
                                page.show_note(tf("player_resuming_at", &[&pv::clock(at)]), cx);
                                page.replay_jump(at);
                            }
                            page.start(at, cx);
                            page.follow_chat(cx);
                        }
                    }
                    Some(Err(e)) => {
                        page.phase = Phase::Failed(tf("player_video_failed", &[&e]).to_string())
                    }
                    None => page.phase = Phase::Failed(t("player_video_failed_plain").to_string()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Picks the variant for the chosen quality and plays it (from `at` seconds).
    fn start(&mut self, at: Option<f64>, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        self.stop_player();
        self.phase = Phase::Loading;
        self.pending_seek = at.filter(|s| *s > 1.0);
        let master = self.info.master_url.clone();
        let height = if self.audio_only { 1 } else { self.max_height };
        cx.spawn(async move |this, cx| {
            let direct = master
                .to_ascii_lowercase()
                .split('?')
                .next()
                .is_some_and(|p| p.ends_with(".mp4"));
            let variant = if direct {
                None
            } else {
                // Through the core's client: the manifest is behind Cloudflare, which turns other clients away.
                let url = master.clone();
                let fetched = rt::spawn(async move {
                    let request =
                        kciktv_core::http::Request::get(url.clone()).header("Accept", "*/*");
                    let reply = rt::http().send(request).await?;
                    if !reply.is_success() {
                        anyhow::bail!("HTTP {}", reply.status);
                    }
                    Ok(kciktv_hls::pick_vod_variant(&url, &reply.body, height)?)
                })
                .await;
                match fetched {
                    Some(Ok(variant)) => Some(variant),
                    Some(Err(e)) => {
                        log::warn!("vod: the variants could not be read ({e:#}); the player picks");
                        None
                    }
                    None => None,
                }
            };
            let _ = this.update(cx, |page, cx| {
                if page.generation != generation {
                    return;
                }
                let (url, heights, rates) = match variant {
                    Some(v) => (v.media_url, v.heights, v.frame_rates),
                    None => (master, Vec::new(), Vec::new()),
                };
                if matches!(page.target, VodTarget::Video { .. }) {
                    page.find_stills(&url, generation, cx);
                }
                if !heights.is_empty() {
                    page.heights = heights;
                    page.rates = rates;
                }
                page.open_player(&url, cx);
            });
        })
        .detach();
        cx.notify();
    }

    /// Finds the recording's folder for the seek stills: in the rendition's URL, else (older CDN-served VODs) its first segment's.
    fn find_stills(&mut self, media_url: &str, generation: u64, cx: &mut Context<Self>) {
        self.stills = crate::player::seek_thumbs::base_of(media_url);
        if self.stills.is_some() || !media_url.starts_with("https://") {
            return;
        }
        let url = media_url.to_string();
        let fetch = rt::spawn(async move {
            let request = kciktv_core::http::Request::get(url).header("Accept", "*/*");
            let reply = rt::http().send(request).await.ok()?;
            reply
                .is_success()
                .then(|| {
                    reply
                        .body
                        .lines()
                        .filter(|l| !l.starts_with('#'))
                        .find_map(crate::player::seek_thumbs::base_of)
                })
                .flatten()
        });
        cx.spawn(async move |this, cx| {
            let base = fetch.await.flatten();
            let _ = this.update(cx, |page, _| {
                if page.generation == generation {
                    page.stills = base;
                }
            });
        })
        .detach();
    }

    fn open_player(&mut self, url: &str, cx: &mut Context<Self>) {
        let options = Options {
            audio: AudioOutput::Default,
            volume: self.volume,
            muted: self.muted,
            min_buffer: Duration::from_millis(1_500),
            video: !self.audio_only,
            speed: player_prefs::get().speed,
            effects: player_prefs::effects(),
            ..Default::default()
        };
        let player = pv::open_recording(url, options);
        if self.out_of_sight && !self.audio_only {
            player.set_picture(false);
        }
        let events = player.events();
        self.player = Some(player);
        self.phase = Phase::Ready;
        self.picture_ready = false;
        self.buffering = true;
        self.ended = false;
        let Some(events) = events else { return };
        let generation = self.generation;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let batch: Vec<Event> = events.try_iter().collect();
                let alive = this.update(cx, |page, cx| {
                    if page.generation != generation {
                        return false;
                    }
                    page.tick(cx);
                    if batch.is_empty() {
                        return true;
                    }
                    for event in batch {
                        page.on_event(event);
                    }
                    if std::mem::take(&mut page.ended_now) {
                        cx.emit(VodEvent::Ended);
                    }
                    cx.notify();
                    true
                });
                if !matches!(alive, Ok(true)) {
                    return;
                }
            }
        })
        .detach();
    }

    fn on_event(&mut self, event: Event) {
        match event {
            Event::Opened(info) => {
                if self.info.duration.is_none() {
                    self.info.duration = info.duration;
                }
                if let (Some(at), Some(player)) = (self.pending_seek.take(), &self.player) {
                    player.seek(at);
                }
            }
            Event::FirstPicture => {
                self.picture_ready = true;
                self.buffering = false;
            }
            Event::State(State::Buffering) => self.buffering = true,
            Event::State(State::Playing) => {
                self.buffering = false;
                self.ended = false;
                if self.audio_only || self.out_of_sight {
                    self.picture_ready = true;
                }
            }
            Event::State(State::Ended) => {
                if !self.ended {
                    self.ended_now = true;
                }
                self.ended = true;
                self.save_progress(true);
            }
            Event::State(State::Error(e)) => {
                self.stop_player();
                self.phase = Phase::Failed(tf("player_playback_error", &[&e]).to_string());
            }
            Event::Subtitle(line) => {
                self.caption = line.and_then(|s| match &*s {
                    kciktv_player::Subtitle::Text(text) => Some(SharedString::from(text.clone())),
                    _ => None,
                });
            }
            _ => {}
        }
    }

    fn stop_player(&mut self) {
        pv::stop_player(self.player.take(), None);
        self.picture_ready = false;
        media_controls::hide(self.id);
    }

    fn duration(&self) -> Option<f64> {
        self.player
            .as_ref()
            .and_then(|p| p.duration())
            .or(self.info.duration)
            .filter(|d| *d > 0.)
    }

    /// A seek was asked for in the last moment (its target stands in for the position).
    fn seeking(&self) -> bool {
        self.seeking_to
            .is_some_and(|(_, at)| at.elapsed() < SEEK_HOLD)
    }

    fn position(&self) -> f64 {
        if let Some((target, _)) = self.seeking_to.filter(|_| self.seeking()) {
            return target;
        }
        self.player
            .as_ref()
            .and_then(|p| p.position())
            .unwrap_or(0.)
            .max(0.)
    }

    fn is_paused(&self) -> bool {
        self.player.as_ref().is_some_and(|p| p.is_paused())
    }

    pub fn toggle_pause(&mut self, cx: &mut Context<Self>) {
        if self.ended {
            self.seek_to(0., cx);
            if let Some(player) = &self.player {
                player.resume();
            }
            return;
        }
        let Some(player) = &self.player else { return };
        if player.is_paused() {
            player.resume();
        } else {
            player.pause();
        }
        cx.notify();
    }

    fn seek_to(&mut self, seconds: f64, cx: &mut Context<Self>) {
        let Some(player) = &self.player else { return };
        let end = self.duration().unwrap_or(f64::MAX);
        let target = seconds.clamp(0., (end - 0.5).max(0.));
        let accepted = player.seek(target);
        log::debug!("seek to {target:.1}: {accepted}");
        if accepted {
            self.seeking_to = Some((target, Instant::now()));
            self.ended = false;
            self.replay_jump(target);
        }
        cx.notify();
    }

    fn skip(&mut self, by: f64, cx: &mut Context<Self>) {
        let at = self.position() + by;
        self.seek_to(at, cx);
    }

    fn on_seek_bar(&mut self, fraction: f32, done: bool, cx: &mut Context<Self>) {
        // The drag already ended (a release and a move without the button can both end it).
        if done && self.seek_drag.is_none() {
            return;
        }
        if done {
            self.seek_drag = None;
            if let Some(duration) = self.duration() {
                self.seek_to(fraction as f64 * duration, cx);
            }
        } else {
            self.seek_drag = Some(fraction);
        }
        self.overlay.poke();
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
        self.audio_only = false;
        self.max_height = height;
        settings::update(|s| s.max_height = height);
        crate::system::analytics::feature(if height == 0 { "quality_auto".to_string() } else { format!("quality_{height}p") });
        let at = self.position();
        self.start(Some(at), cx);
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
        let _ = self.root.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if keystroke.modifiers.control || keystroke.modifiers.alt || keystroke.modifiers.platform {
            return;
        }
        match keystroke.key.as_str() {
            "space" | "k" => self.toggle_pause(cx),
            "left" | "j" => self.skip(-SKIP, cx),
            "right" | "l" => self.skip(SKIP, cx),
            "home" => self.seek_to(0., cx),
            "m" => self.toggle_mute(cx),
            "f" => self.set_fullscreen(!self.fullscreen, window, cx),
            "escape" if self.fullscreen => self.set_fullscreen(false, window, cx),
            "up" => self.step_volume(0.05, window, cx),
            "down" => self.step_volume(-0.05, window, cx),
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
        if self.info.channel_slug.is_empty() {
            return;
        }
        self.set_fullscreen(false, window, cx);
        crate::root::go(
            &self.root,
            Route::Channel {
                slug: self.info.channel_slug.clone(),
            },
            cx,
        );
    }

    // ---- chat replay ----

    /// Broadcast time at the player's position.
    fn wall_ms(&self) -> Option<i64> {
        Some(self.info.started_at_ms? + (self.position() * 1000.) as i64)
    }

    fn replay_jump(&mut self, position: f64) {
        let Some(start) = self.info.started_at_ms else {
            return;
        };
        let at = start + (position * 1000.) as i64;
        if (at - self.replay.shown_to_ms).abs() < 15_000 && self.replay.next_ms.is_some() {
            return;
        }
        let serial = self.replay.serial + 1;
        self.replay = Replay {
            serial,
            next_ms: Some(at),
            ..Default::default()
        };
    }

    /// Moves replayed lines onto the screen as the picture reaches them, and fetches ahead.
    fn follow_chat(&mut self, cx: &mut Context<Self>) {
        let (Some(channel_id), Some(_)) = (self.info.channel_id, self.info.started_at_ms) else {
            return;
        };
        self.chat_loop += 1;
        let id = self.chat_loop;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                // None: a newer loop (or no page) took over.
                let wanted = this.update(cx, |page, cx| {
                    (page.chat_loop == id).then(|| page.tick_chat(cx))
                });
                let Ok(Some(wanted)) = wanted else { return };
                let Some((from_ms, serial)) = wanted else {
                    continue;
                };
                let fetched = rt::spawn(replay_window(
                    channel_id,
                    from_ms,
                    from_ms + REPLAY_WINDOW_MS,
                ))
                .await;
                let alive = this.update(cx, |page, _| {
                    if page.replay.serial != serial {
                        return;
                    }
                    page.replay.busy = false;
                    let Some(Ok(reply)) = fetched else {
                        // Try the same place again a little later.
                        page.replay.wait_until = Some(Instant::now() + Duration::from_secs(10));
                        return;
                    };
                    page.replay.wait_until = Some(Instant::now() + Duration::from_secs(1));
                    for message in reply {
                        let Some(at) = message.created_at_ms() else {
                            continue;
                        };
                        if !page.replay.seen.insert(message.id.clone()) {
                            continue;
                        }
                        let sender = message.sender.clone().unwrap_or_default();
                        page.replay.ahead.push_back(ReplayLine {
                            at_ms: at,
                            badges: sender
                                .badges()
                                .iter()
                                .map(|b| (b.badge_type.clone(), b.count))
                                .collect(),
                            name: sender.username.unwrap_or_default(),
                            color: sender.identity.and_then(|i| i.color),
                            parts: message.parts(),
                        });
                    }
                    page.replay.next_ms = Some(from_ms + REPLAY_WINDOW_MS);
                });
                if alive.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    /// Shows what is due; returns where to fetch next when the fetched lines run out soon.
    fn tick_chat(&mut self, cx: &mut Context<Self>) -> Option<(i64, u64)> {
        let now = self.wall_ms()?;
        if self.replay.next_ms.is_none() {
            self.replay.next_ms = Some(now);
        }
        let mut moved = false;
        while self.replay.ahead.front().is_some_and(|l| l.at_ms <= now) {
            let line = self.replay.ahead.pop_front().unwrap();
            self.replay.shown.push_back(line);
            moved = true;
        }
        while self.replay.shown.len() > CHAT_KEEP {
            self.replay.shown.pop_front();
        }
        self.replay.shown_to_ms = now;
        if moved && self.show_chat {
            cx.notify();
        }
        let next = self.replay.next_ms?;
        let waiting = self.replay.wait_until.is_some_and(|at| Instant::now() < at);
        if self.replay.busy || waiting || next > now + 8_000 || self.player.is_none() {
            return None;
        }
        self.replay.busy = true;
        Some((next, self.replay.serial))
    }

    // ---- drawing ----

    fn stage(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let paused = self.is_paused();
        let show_overlay = self.overlay.recent()
            || paused
            || self.bar_hovered
            || self.seek_drag.is_some()
            || !self.picture_ready
            || self.ended;
        let radius = pv::stage_radius(self.fullscreen);
        let mut stage = if self.page_layout && !self.fullscreen {
            pv::stage_bare("vod-stage", self.stage_height(window))
        } else {
            pv::stage_shell("vod-stage", self.fullscreen)
        }
        .track_focus(&self.focus)
        .on_key_down(cx.listener(Self::on_key))
        .on_mouse_move(cx.listener(|page, _, _, cx| {
            if page.overlay.poke() {
                cx.notify();
            }
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|page, _, window, _| {
                window.focus(&page.focus);
                page.pressed = true;
            }),
        )
        .on_click(cx.listener(|page, event: &ClickEvent, window, cx| {
            // A single click pauses only once no second click came (a double click is full screen). Only a
            // press that began on the picture counts (not one that closed a menu over it).
            page.click_serial += 1;
            if !std::mem::take(&mut page.pressed) {
                return;
            }
            match event.click_count() {
                1 => {
                    let serial = page.click_serial;
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(double_click_time()).await;
                        let _ = this.update(cx, |page, cx| {
                            if page.click_serial == serial {
                                page.toggle_pause(cx);
                            }
                        });
                    })
                    .detach();
                }
                2 if page.popped.is_none() => page.set_fullscreen(!page.fullscreen, window, cx),
                _ => {}
            }
        }))
        .when(!show_overlay, |d| d.cursor(CursorStyle::None))
        .child(bounds_probe(self.stage_at.clone()));
        // The flown-in card picture, once landed: the stage's poster while the video opens.
        let poster = self
            .flight
            .as_ref()
            .filter(|f| f.at.elapsed().as_secs_f32() * 1000. >= FLIGHT_MS)
            .and_then(|f| images::ready(&f.url));

        if self.popped.is_some() {
            return stage
                .child(pv::popped_state(
                    "vod-popout",
                    cx.listener(|page, _: &ClickEvent, _, cx| {
                        if let Some(handle) = page.popped.take() {
                            let _ = handle.update(cx, |_, window, _| window.remove_window());
                        }
                        cx.notify();
                    }),
                ))
                .into_any_element();
        }

        let backdrop = images::get(&self.info.thumbnail, cx);
        match self.phase.clone() {
            Phase::Mature => {
                stage = stage
                    .child(pv::backdrop(backdrop, radius))
                    .child(pv::mature_gate(
                        &self.info.title,
                        cx.listener(|page, _: &ClickEvent, _, cx| page.accept_mature(cx)),
                        cx.listener(|page, _: &ClickEvent, _, cx| {
                            crate::root::go(&page.root, Route::Home, cx)
                        }),
                    ));
                return stage.into_any_element();
            }
            Phase::Failed(message) => {
                stage = stage.child(pv::stage_state(
                    "triangle-alert",
                    theme::danger(),
                    t("player_video_error_title"),
                    Some(message.into()),
                    vec![
                        widgets::primary_button_icon("vod-retry", Some("refresh-cw"), t("retry"))
                            .on_click(cx.listener(|page, _: &ClickEvent, _, cx| page.load(cx)))
                            .into_any_element(),
                    ],
                ));
                return stage.into_any_element();
            }
            Phase::Loading => {
                let shown = if self.fullscreen {
                    backdrop.clone()
                } else {
                    poster.clone()
                };
                stage = stage.child(pv::opening("vod-opening", shown, None, radius))
            }
            Phase::Ready => {
                if let Some(texture) =
                    pv::texture(self.player.as_ref()).filter(|_| self.picture_ready)
                {
                    stage = stage.child(pv::stage_picture(
                        texture,
                        window,
                        radius,
                        ("vod-reveal", self.generation),
                    ));
                } else if self.audio_only && self.picture_ready {
                    stage = stage.when_some(backdrop.clone(), |d, image| {
                        d.child(
                            img(image)
                                .absolute()
                                .inset_0()
                                .size_full()
                                .object_fit(ObjectFit::Cover)
                                .rounded(px(radius))
                                .opacity(0.18),
                        )
                    });
                    stage = stage.child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap(px(theme::S3))
                            .child(pv::avatar_glow(&self.info.avatar, 88., true, cx))
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(FontWeight::BOLD)
                                    .child(self.info.channel_name.clone()),
                            )
                            .child(widgets::soft_pill(Some("music-2"), t("quality_audio_only"))),
                    );
                }
                if self.ended {
                    stage = stage.child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(px(radius))
                            .bg(pv::black(0.35))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(ui::fade_in(
                                "vod-ended",
                                pv::state_card(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .gap(px(theme::S3))
                                        .px(px(theme::S8))
                                        .py(px(theme::S6))
                                        .child(
                                            pv::glass_disc("vod-again", "refresh-cw", 68., 28.)
                                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                    cx.stop_propagation()
                                                })
                                                .on_click(cx.listener(
                                                    |page, _: &ClickEvent, _, cx| {
                                                        cx.stop_propagation();
                                                        page.toggle_pause(cx)
                                                    },
                                                )),
                                        )
                                        .child(
                                            div()
                                                .text_base()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(t("player_watch_again")),
                                        )
                                        .when(!self.info.title.is_empty(), |d| {
                                            d.child(
                                                div()
                                                    .max_w(px(360.))
                                                    .text_sm()
                                                    .text_center()
                                                    .text_color(theme::muted())
                                                    .truncate()
                                                    .child(self.info.title.clone()),
                                            )
                                        }),
                                ),
                            )),
                    );
                } else if !self.picture_ready {
                    let shown = if self.fullscreen {
                        backdrop.clone()
                    } else {
                        poster.clone()
                    };
                    stage = stage.child(pv::opening("vod-opening", shown, None, radius));
                } else if self.buffering || self.seeking() {
                    stage = stage.child(pv::spinner_over("vod-buffering"));
                } else if paused && self.texture_shown() {
                    stage = stage.child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                pv::center_play("vod-center-play", false)
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_click(cx.listener(|page, _: &ClickEvent, _, cx| {
                                        cx.stop_propagation();
                                        page.toggle_pause(cx)
                                    })),
                            ),
                    );
                }
            }
        }
        if self.show_stats {
            let top = if self.fullscreen && show_overlay {
                78.
            } else {
                theme::S3
            };
            stage = stage.child(pv::stats_card(
                top,
                self.stats_lines(),
                cx.listener(|page, _: &ClickEvent, _, cx| {
                    page.show_stats = false;
                    cx.notify();
                }),
            ));
        }
        if self.phase == Phase::Ready {
            let height = if self.fullscreen {
                f32::from(window.viewport_size().height)
            } else {
                self.stage_height(window)
            };
            let controls = show_overlay.then(|| self.duration().is_some());
            stage = stage.children(pv::captions_overlay(
                self.caption.as_ref(),
                self.fullscreen,
                controls,
                height,
            ));
        }
        // The panels over the captions.
        if let Some(panel) = &self.eq_panel {
            let bottom = if show_overlay && self.phase == Phase::Ready {
                pv::dock_top(self.fullscreen, self.duration().is_some())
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
            let bottom = if show_overlay && self.phase == Phase::Ready {
                pv::dock_top(self.fullscreen, self.duration().is_some())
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
        if show_overlay {
            if self.fullscreen {
                stage = stage.child(
                    pv::top_scrim(false)
                        .child(pv::avatar_glow(&self.info.avatar, 34., false, cx))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .min_w_0()
                                .child(
                                    div()
                                        .font_weight(FontWeight::BOLD)
                                        .child(self.info.channel_name.clone()),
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
            if self.phase == Phase::Ready {
                stage = stage.child(self.controls(window, cx));
            }
        }
        stage.into_any_element()
    }

    /// The player's height on the page: 16:9 of the middle column, at most the room under the top bar.
    fn stage_height(&self, window: &Window) -> f32 {
        let chat = if self.chat_room() {
            chat_width(window)
        } else {
            0.
        };
        let width = pv::stage_width(window, true, chat);
        let room =
            f32::from(window.viewport_size().height) - crate::ui::titlebar::HEIGHT - 2. * pv::PAGE_GAP;
        (width * 9. / 16.).min(room).max(200.)
    }

    /// A picture (not only sound) is on screen.
    fn texture_shown(&self) -> bool {
        self.picture_ready && !self.audio_only
    }

    /// What the settings panel shows and does, read each time it is drawn.
    fn panel_settings(&self, window: &Window) -> crate::player::captions_panel::PlayerSettings {
        let chat = if !self.fullscreen && self.chat_room() {
            chat_width(window)
        } else {
            0.
        };
        let compact = pv::stage_width(window, !self.fullscreen, chat) < pv::COMPACT_BELOW;
        let audio_only = self.audio_only;
        let me = self.me.clone();
        let pick: Rc<dyn Fn(i32, &mut App)> = Rc::new(move |h, cx| {
            let _ = me.update(cx, |page, cx| {
                if h < 0 {
                    page.set_audio_only(!page.audio_only, cx)
                } else {
                    page.set_quality(h, cx)
                }
            });
        });
        let me = self.me.clone();
        let open_sound: pv::MenuAction = Rc::new(move |_, cx| {
            let _ = me.update(cx, |page, cx| page.open_eq(cx));
        });
        let me = self.me.clone();
        let toggle_stats: pv::MenuAction = Rc::new(move |_, cx| {
            let _ = me.update(cx, |page, cx| {
                page.show_stats = !page.show_stats;
                cx.notify();
            });
        });
        let me = self.me.clone();
        let screenshot: Option<pv::MenuAction> = (compact && !audio_only).then(|| {
            Rc::new(move |_: &mut Window, cx: &mut App| {
                let _ = me.update(cx, |page, cx| page.screenshot(cx));
            }) as pv::MenuAction
        });
        let me = self.me.clone();
        let pop_out: Option<pv::MenuAction> = compact.then(|| {
            Rc::new(move |window: &mut Window, cx: &mut App| {
                let _ = me.update(cx, |page, cx| page.pop_out(window, cx));
            }) as pv::MenuAction
        });
        crate::player::captions_panel::PlayerSettings {
            auto_label: t("player_quality_best"),
            heights: self.heights.clone(),
            rates: self.rates.clone(),
            chosen: self.max_height,
            audio_only,
            pick,
            recording: true,
            open_sound,
            stats: self.show_stats,
            toggle_stats,
            screenshot,
            pop_out,
            reload: None,
        }
    }

    fn controls(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let chat = if !self.fullscreen && self.chat_room() {
            chat_width(window)
        } else {
            0.
        };
        let compact = pv::stage_width(window, !self.fullscreen, chat) < pv::COMPACT_BELOW;
        let paused = self.is_paused() || self.ended;
        let duration = self.duration();
        let position = self.position();
        let fraction = duration.map(|d| (position / d) as f32).unwrap_or(0.);
        let shown_at = self
            .seek_drag
            .and_then(|f| duration.map(|d| f as f64 * d))
            .unwrap_or(position);
        let me = self.me.clone();
        let on_seek: pv::SeekFn = Rc::new(move |fraction, done, _, cx| {
            let _ = me.update(cx, |page, cx| page.on_seek_bar(fraction, done, cx));
        });
        let me = self.me.clone();
        let on_hover: pv::HoverFn = Rc::new(move |at, _, cx| {
            let _ = me.update(cx, |page, cx| {
                if page.seek_hover != at {
                    page.seek_hover = at;
                    cx.notify();
                }
            });
        });
        let buffered = match (duration, self.player.as_ref()) {
            (Some(d), Some(player)) if d > 0. => Some(
                ((position
                    + player
                        .stats()
                        .video_buffered
                        .max(player.stats().audio_buffered))
                    / d) as f32,
            ),
            _ => None,
        };
        let hover = duration.and_then(|d| {
            self.seek_drag
                .or(self.seek_hover)
                .map(|f| (f, SharedString::from(pv::clock(f as f64 * d))))
        });
        // The still at the time under the mouse (past broadcasts only).
        let preview = match (&self.stills, duration, self.seek_drag.or(self.seek_hover)) {
            (Some(base), Some(d), Some(f)) => Some(crate::player::seek_thumbs::get(base, f as f64 * d, cx)),
            _ => None,
        };

        let settings_open = self
            .captions_panel
            .as_ref()
            .is_some_and(|panel| panel.read(cx).has_settings());
        let speed = player_prefs::get().speed;
        let me = self.me.clone();
        let volume = pv::volume_control(
            "vod-volume",
            self.muted,
            self.volume,
            &self.volume_slider,
            self.volume_open,
            cx.listener(|page, _: &ClickEvent, _, cx| page.toggle_mute(cx)),
            move |hovered, _, cx| {
                let _ = me.update(cx, |page, cx| {
                    if page.volume_open != *hovered {
                        page.volume_open = *hovered;
                        cx.notify();
                    }
                });
            },
        );

        let left = pv::ctrl_row()
            .child(
                pv::play_ctrl(
                    "vod-play",
                    if self.ended {
                        "refresh-cw"
                    } else if paused {
                        "play"
                    } else {
                        "pause"
                    },
                    if paused {
                        t("player_play_tip")
                    } else {
                        t("player_pause_tip")
                    },
                )
                .on_click(cx.listener(|page, _: &ClickEvent, _, cx| page.toggle_pause(cx))),
            )
            .when(!compact, |d| {
                d.child(
                    pv::ctrl("vod-back", "undo-2", t("player_back_10"))
                        .on_click(cx.listener(|page, _: &ClickEvent, _, cx| page.skip(-SKIP, cx))),
                )
                .child(
                    pv::ctrl("vod-forward", "redo-2", t("player_forward_10"))
                        .on_click(cx.listener(|page, _: &ClickEvent, _, cx| page.skip(SKIP, cx))),
                )
            })
            .child(volume)
            .child(pv::time_text(match duration {
                Some(d) => format!("{} / {}", pv::clock(shown_at), pv::clock(d)),
                None => pv::clock(shown_at),
            }))
            .when((speed - 1.0).abs() > 1e-3, |d| {
                d.child(pv::bar_pill(format!("{speed}x"), theme::accent().into()))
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
                        pv::quality_badge("vod-quality", surface.height, &self.rates.clone(), open)
                            .on_click(cx.listener(|page, _: &ClickEvent, _, cx| {
                                page.toggle_quality_panel(cx)
                            }))
                    }),
            )
            .when(self.uuid().is_some() && session::signed_in(), |d| {
                d.child(
                    pv::ctrl("vod-create-clip", "scissors", t("player_create_clip")).on_click(
                        cx.listener(|page, _: &ClickEvent, window, cx| {
                            page.open_clip_maker(window, cx)
                        }),
                    ),
                )
            })
            .when(!self.audio_only && !compact, |d| {
                d.child(
                    pv::ctrl("vod-screenshot", "camera", t("player_screenshot"))
                        .on_click(cx.listener(|page, _: &ClickEvent, _, cx| page.screenshot(cx))),
                )
            })
            .when(!compact, |d| {
                d.child(
                    pv::ctrl("vod-pop-out", "picture-in-picture-2", t("player_pop_out")).on_click(
                        cx.listener(|page, _: &ClickEvent, window, cx| page.pop_out(window, cx)),
                    ),
                )
            })
            .child(pv::captions_ctrl("vod-captions", {
                let me = self.me.clone();
                Rc::new(move |_, cx| {
                    let _ = me.update(cx, |page, cx| page.toggle_captions_panel(cx));
                })
            }))
            .child(
                pv::ctrl_on("vod-settings", "settings", t("settings"), settings_open).on_click(
                    cx.listener(|page, _: &ClickEvent, _, cx| page.toggle_settings_panel(cx)),
                ),
            )
            .when(!self.fullscreen && self.has_chat(), |d| {
                d.child(
                    pv::ctrl_on(
                        "vod-chat",
                        if self.show_chat {
                            "panel-right-close"
                        } else {
                            "panel-right-open"
                        },
                        if self.show_chat {
                            t("player_hide_chat")
                        } else {
                            t("player_show_chat")
                        },
                        !self.show_chat,
                    )
                    .on_click(cx.listener(|page, _: &ClickEvent, _, cx| {
                        page.show_chat = !page.show_chat;
                        cx.notify();
                    })),
                )
            })
            .child(
                pv::ctrl(
                    "vod-fullscreen",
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
                .on_click(cx.listener(|page, _: &ClickEvent, window, cx| {
                    page.set_fullscreen(!page.fullscreen, window, cx)
                })),
            );

        pv::control_dock(self.fullscreen)
            .id("vod-controls")
            .on_hover(cx.listener(|page, hovered: &bool, _, cx| {
                page.bar_hovered = *hovered;
                cx.notify();
            }))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .when(duration.is_some(), |d| {
                d.child(pv::seek_bar(pv::Seek {
                    fraction,
                    dragging: self.seek_drag,
                    buffered,
                    hover,
                    preview,
                    on_seek,
                    on_hover,
                }))
            })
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
        lines.push((t("stat_playback_rate"), format!("{:.2}x", player.speed())));
        lines
    }

    /// The broadcast's chat can be replayed beside it.
    fn has_chat(&self) -> bool {
        self.info.channel_id.is_some() && self.info.started_at_ms.is_some()
    }

    /// The clicked card's picture flying to the stage, over the page; `None` once landed or before the stage is laid out.
    fn flying(&self, window: &mut Window) -> Option<AnyElement> {
        let flight = self.flight.as_ref()?;
        let elapsed = flight.at.elapsed().as_secs_f32() * 1000.;
        if elapsed >= FLIGHT_MS || self.fullscreen || !self.page_layout {
            return None;
        }
        window.request_animation_frame();
        let (to, page) = (self.stage_at.get()?, self.page_at.get()?);
        let image = images::ready(&flight.url)?;
        let t = gpui::ease_out_quint()((elapsed / FLIGHT_MS).clamp(0., 1.));
        let lerp =
            |a: gpui::Pixels, b: gpui::Pixels| f32::from(a) + (f32::from(b) - f32::from(a)) * t;
        let from = flight.from;
        let radius = crate::ui::cards::PIC_R + (pv::stage_radius(false) - crate::ui::cards::PIC_R) * t;
        Some(
            gpui::deferred(
                div()
                    .absolute()
                    .left(px(
                        lerp(from.origin.x, to.origin.x) - f32::from(page.origin.x)
                    ))
                    .top(px(
                        lerp(from.origin.y, to.origin.y) - f32::from(page.origin.y)
                    ))
                    .w(px(lerp(from.size.width, to.size.width)))
                    .h(px(lerp(from.size.height, to.size.height)))
                    .rounded(px(radius))
                    .shadow(theme::float_shadow())
                    .child(
                        img(image)
                            .size_full()
                            .rounded(px(radius))
                            .object_fit(ObjectFit::Cover),
                    ),
            )
            .with_priority(3)
            .into_any_element(),
        )
    }

    /// The chat replay's column is kept: shown, or still opening (held so the picture doesn't widen then shrink).
    fn chat_room(&self) -> bool {
        self.show_chat && (self.has_chat() || (self.page_layout && self.phase == Phase::Loading))
    }

    fn header(&self, cx: &mut Context<Self>) -> AnyElement {
        // The actions drop under the details when the column is narrow.
        let bar = pv::page_panel()
            .flex()
            .flex_wrap()
            .flex_none()
            .items_center()
            .gap(px(theme::S3))
            .px(px(theme::S4))
            .py(px(theme::S3));
        if self.phase == Phase::Loading && self.info.channel_name.is_empty() {
            return bar
                .child(ui::skeleton("vod-head-avatar", px(60.), px(60.), 30.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .gap(px(8.))
                        .child(ui::skeleton("vod-head-name", px(140.), px(15.), 4.))
                        .child(ui::skeleton("vod-head-title", relative(0.5), px(14.), 4.))
                        .child(ui::skeleton("vod-head-meta", px(260.), px(20.), 10.)),
                )
                .into_any_element();
        }
        let mut meta = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .pt(px(3.));
        meta = meta.child(if self.info.clip {
            pv::meta_chip("scissors", theme::accent(), t("category_clip"))
        } else {
            pv::meta_chip("film", theme::accent(), t("player_past_broadcast"))
        });
        if !self.info.category.is_empty() {
            meta = meta.child(pv::accent_chip("gamepad-2", self.info.category.clone()));
        }
        if let Some(duration) = self.info.duration {
            meta = meta.child(
                pv::meta_chip("clock", theme::muted(), pv::clock(duration))
                    .font_family(theme::FONT_MONO),
            );
        }
        if !self.info.date.is_empty() {
            meta = meta.child(pv::meta_chip(
                "calendar",
                theme::muted(),
                self.info.date.clone(),
            ));
        }
        if let Some(views) = self.info.views {
            meta = meta.child(pv::meta_chip(
                "eye",
                theme::muted(),
                crate::format_count(views),
            ));
        }
        let download = self.download.as_ref().map(|progress| {
            let (done, total) = (
                progress.0.load(Ordering::Relaxed),
                progress.1.load(Ordering::Relaxed),
            );
            if total > 0 {
                tf("downloading_percent", &[&(done * 100 / total.max(1))])
            } else {
                t("downloading")
            }
        });
        let actions = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(theme::S2))
            .when(self.info.clip && self.info.livestream_id.is_some(), |d| {
                d.child(
                    widgets::primary_button_icon(
                        "clip-full-vod",
                        Some("tv-minimal-play"),
                        t("watch_full_vod"),
                    )
                    .on_click(cx.listener(|page, _: &ClickEvent, _, cx| page.watch_full_vod(cx))),
                )
            })
            .when(
                self.info.clip && !self.info.clip_id.is_empty(),
                |d| match download {
                    Some(label) => d.child(widgets::busy_button("clip-download", label)),
                    None => d.child(
                        widgets::button_icon("clip-download", Some("download"), t("download"))
                            .on_click(
                                cx.listener(|page, _: &ClickEvent, _, cx| page.download_clip(cx)),
                            ),
                    ),
                },
            );
        let content = div()
            .flex()
            .items_center()
            .gap(px(theme::S3))
            .min_w(px(260.))
            .flex_1()
            .child(
                div()
                    .id("vod-head-avatar")
                    .cursor_pointer()
                    .on_click(
                        cx.listener(|page, _: &ClickEvent, window, cx| {
                            page.open_channel(window, cx)
                        }),
                    )
                    .child(pv::avatar_glow(&self.info.avatar, 52., false, cx)),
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
                            .gap(px(6.))
                            .child(
                                div()
                                    .id("vod-channel")
                                    .text_size(px(18.))
                                    .font_weight(FontWeight::BOLD)
                                    .cursor_pointer()
                                    .hover(|s| s.text_color(theme::accent()))
                                    .on_click(cx.listener(|page, _: &ClickEvent, window, cx| {
                                        page.open_channel(window, cx)
                                    }))
                                    .child(self.info.channel_name.clone()),
                            )
                            .children(
                                widgets::badge_verified(16., cx).filter(|_| self.info.verified),
                            ),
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
        let key = match &self.target {
            VodTarget::Video { uuid, .. } => uuid.clone(),
            VodTarget::Clip { id, .. } => id.clone(),
        };
        bar.child(pv::enter(
            SharedString::from(format!("vod-head-{key}")),
            content,
        ))
        .child(actions)
        .into_any_element()
    }

    /// The subscriber badge image for `months`, from the channel's own badges.
    fn sub_badge(&self, months: Option<i64>) -> Option<&str> {
        let months = months.unwrap_or(1);
        self.info
            .sub_badges
            .iter()
            .filter(|(m, _)| *m <= months)
            .max_by_key(|(m, _)| *m)
            .map(|(_, url)| url.as_str())
    }

    /// The chat replay's lines at the playing time, for a host showing them elsewhere; `None` without a replay.
    pub fn replay_list(&self, cx: &mut App) -> Option<gpui::Div> {
        self.has_chat().then(|| self.replay_lines(cx))
    }

    fn replay_lines(&self, cx: &mut App) -> gpui::Div {
        let lines = self
            .replay
            .shown
            .iter()
            .rev()
            .take(80)
            .cloned()
            .collect::<Vec<_>>();
        let mut list = div()
            .flex()
            .flex_col_reverse()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .px(px(theme::S3))
            .py(px(theme::S2))
            .gap(px(6.));
        if lines.is_empty() && !(self.replay.busy || self.phase == Phase::Loading) {
            list = list.justify_center();
        }
        if lines.is_empty() {
            if self.replay.busy || self.phase == Phase::Loading {
                list = list.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(theme::S3))
                        .children((0..8).map(|i| {
                            div()
                                .flex()
                                .gap(px(theme::S2))
                                .child(ui::skeleton(
                                    ElementId::NamedInteger("replay-sk-n".into(), i),
                                    px(56. + (i % 3) as f32 * 14.),
                                    px(12.),
                                    4.,
                                ))
                                .child(ui::skeleton(
                                    ElementId::NamedInteger("replay-sk-t".into(), i),
                                    relative(0.35 + (i % 4) as f32 * 0.12),
                                    px(12.),
                                    4.,
                                ))
                        })),
                );
            } else {
                list = list.child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(theme::S2))
                        .py(px(48.))
                        .child(ui::icon("message-square", 26.).text_color(theme::dim()))
                        .child(
                            div()
                                .text_sm()
                                .text_center()
                                .text_color(theme::muted())
                                .child(t("player_chat_replay_empty")),
                        ),
                );
            }
        }
        for line in lines {
            // Badges, the name, words and emotes flow together and wrap.
            let mut row = div()
                .flex_none()
                .w_full()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_x(px(4.))
                .text_sm()
                .line_height(px(22.));
            for (kind, count) in &line.badges {
                let image = if kind == "subscriber" {
                    self.sub_badge(*count)
                } else {
                    None
                };
                if let Some(badge) = crate::chat::badges::badge(kind, *count, image, px(18.), cx) {
                    row = row.child(badge);
                }
            }
            row = row.child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme::name_color(line.color.as_deref()))
                    .child(format!("{}:", line.name)),
            );
            for part in &line.parts {
                match part {
                    ContentPart::Text(text) => {
                        for word in text.split_whitespace() {
                            row = row.child(div().child(word.to_string()));
                        }
                    }
                    ContentPart::Emote { url, .. } => {
                        row = match images::get(url, cx) {
                            Some(image) => row.child(
                                img(image)
                                    .h(px(26.))
                                    .max_w(px(80.))
                                    .object_fit(ObjectFit::Contain),
                            ),
                            // Holds the emote's place while it loads (no jump).
                            None => {
                                row.child(div().size(px(26.)).rounded(px(6.)).bg(theme::skeleton()))
                            }
                        };
                    }
                }
            }
            list = list.child(row);
        }
        list
    }

    fn chat(&self, window: &Window, cx: &mut App) -> AnyElement {
        let list = self.replay_lines(cx);
        pv::page_panel()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(chat_width(window)))
            .h_full()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(theme::S2))
                    .h(px(50.))
                    .px(px(theme::S3))
                    .border_b_1()
                    .border_color(theme::edge())
                    .child(widgets::icon_tile("history", 28., theme::accent()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t("player_chat_replay")),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(5.))
                            .h(px(22.))
                            .px(px(8.))
                            .rounded_full()
                            .bg(theme::glass_fill())
                            .border_1()
                            .border_color(theme::edge())
                            .text_xs()
                            .text_color(theme::muted())
                            .child(div().size(px(6.)).rounded_full().bg(theme::accent()))
                            .child(t("player_chat_replay_synced")),
                    ),
            )
            .child(list)
            .into_any_element()
    }
}

/// The chat replay's panel while the video opens: its frame and title, the lines still to come.
fn chat_placeholder(window: &Window) -> AnyElement {
    let mut lines = div().flex().flex_col().gap(px(14.)).p(px(theme::S3));
    for (i, w) in [0.7, 0.45, 0.85, 0.6, 0.75, 0.5].into_iter().enumerate() {
        lines = lines.child(ui::skeleton(
            SharedString::from(format!("vod-chat-sk-{i}")),
            relative(w),
            px(12.),
            4.,
        ));
    }
    pv::page_panel()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(chat_width(window)))
        .h_full()
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(theme::S2))
                .h(px(50.))
                .px(px(theme::S3))
                .border_b_1()
                .border_color(theme::edge())
                .child(widgets::icon_tile("history", 28., theme::accent()))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(t("player_chat_replay")),
                ),
        )
        .child(lines)
        .into_any_element()
}

fn chat_width(window: &Window) -> f32 {
    if f32::from(window.viewport_size().width) < 1180. {
        280.
    } else {
        theme::CHAT_W
    }
}

/// A channel's subscriber badges as (months, image).
fn sub_badges(channel: &kciktv_core::models::channel::ChannelDetail) -> Vec<(i64, String)> {
    channel
        .subscriber_badges
        .iter()
        .filter_map(|b| {
            let url = b
                .badge_image
                .as_ref()
                .and_then(|i| i.src.clone().or(i.url.clone()))
                .filter(|u| !u.is_empty())?;
            Some((b.months.unwrap_or(1), url))
        })
        .collect()
}

impl Drop for VodPage {
    fn drop(&mut self) {
        self.save_progress(true);
        self.stop_player();
    }
}

/// The system's double-click time (a single click waits that long).
fn double_click_time() -> Duration {
    #[cfg(windows)]
    {
        let ms = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime() };
        Duration::from_millis(ms.clamp(150, 900) as u64)
    }
    #[cfg(not(windows))]
    {
        Duration::from_millis(400)
    }
}

/// Downloads `url` into `Downloads/KCIKTV`, counting the bytes into `progress` (done, total).
fn save_download(
    url: &str,
    title: &str,
    clip_id: &str,
    progress: &(AtomicU64, AtomicU64),
) -> anyhow::Result<std::path::PathBuf> {
    use std::io::{Read, Write};
    let reply = ureq::get(url)
        .set("User-Agent", kciktv_hls::BROWSER_USER_AGENT)
        .call()?;
    if let Some(total) = reply
        .header("Content-Length")
        .and_then(|v| v.parse::<u64>().ok())
    {
        progress.1.store(total, Ordering::Relaxed);
    }
    let folder = dirs::download_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(std::env::temp_dir)
        .join("KCIKTV");
    std::fs::create_dir_all(&folder)?;
    let safe: String = title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect::<String>()
        .trim()
        .chars()
        .take(60)
        .collect();
    let path = folder.join(format!("{safe} {clip_id}.mp4"));
    let partial = path.with_extension("mp4.part");
    let mut file = std::fs::File::create(&partial)?;
    let mut reader = reply.into_reader();
    let mut buffer = vec![0u8; 256 * 1024];
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        file.write_all(&buffer[..read])?;
        progress.0.fetch_add(read as u64, Ordering::Relaxed);
    }
    file.flush()?;
    drop(file);
    std::fs::rename(&partial, &path)?;
    Ok(path)
}

impl Render for VodPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.fullscreen
            && !window.is_fullscreen()
            && self.fullscreen_since.elapsed() > Duration::from_secs(1)
        {
            self.fullscreen = false;
            let _ = self.root.update(cx, |_, cx| cx.notify());
        }
        // The window's ambient backdrop: the video's thumbnail, blurred.
        crate::ui::backdrop::set_image(Some(&self.info.thumbnail), cx);
        let stage = self.stage(window, cx);
        if self.page_layout && self.about.is_none() {
            let slug = match &self.target {
                VodTarget::Video { channel_slug, .. } | VodTarget::Clip { channel_slug, .. } => {
                    channel_slug.clone()
                }
            };
            if !slug.is_empty() {
                self.about = Some(cx.new(|cx| crate::player::watch_about::ChannelAbout::new(slug, cx)));
            }
        }
        let column = if self.fullscreen {
            div()
                .id("vod-column")
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .h_full()
                .child(stage)
        } else if !self.page_layout {
            div()
                .id("vod-column")
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .h_full()
                .gap(px(pv::PAGE_GAP))
                .child(stage)
                .child(self.header(cx))
        } else {
            // As on the live page: the picture at the top with nothing around it, the header right under it,
            // then the channel's About; this column scrolls on its own while the chat stays put.
            div()
                .id("vod-column")
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .h_full()
                .overflow_y_scroll()
                .track_scroll(&self.column_scroll)
                .gap(px(pv::PAGE_GAP))
                .pb(px(theme::S8))
                .child(stage)
                .child(div().flex_none().child(self.header(cx)))
                .when_some(self.about.clone(), |d, about| {
                    d.child(div().flex_none().pt(px(theme::S2)).child(about))
                })
        };
        let chat = !self.fullscreen && self.chat_room();
        // The page comes in rising (no fade: the About under the picture is a view of its own, which an opacity
        // animation would leave faded); the picture fades up on its own.
        let rise = |id: &'static str, el: gpui::Stateful<gpui::Div>| {
            gpui::AnimationExt::with_animation(
                el,
                id,
                gpui::Animation::new(Duration::from_millis(300))
                    .with_easing(gpui::ease_out_quint()),
                |d, t| crate::ui::kit::nudge(d, 0., (1. - t) * 18.),
            )
        };
        // A flying card lands on the stage itself; the column doesn't move under it.
        let column = if self.flight.is_some() {
            column.into_any_element()
        } else {
            rise("vod-column-in", column).into_any_element()
        };
        if self.picture_ready && self.flight.is_some() {
            self.flight = None;
        }
        let flying = self.flying(window);
        let clip_maker = self.clip_maker.as_ref().map(|(maker, _)| maker.clone());
        div()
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
            .child(bounds_probe(self.page_at.clone()))
            .child(column)
            .children(flying)
            .when(chat, |d| {
                let panel = if self.has_chat() {
                    self.chat(window, cx)
                } else {
                    chat_placeholder(window)
                };
                d.child(rise(
                    "vod-chat-in",
                    div()
                        .id("vod-chat-slot")
                        .flex()
                        .flex_none()
                        .h_full()
                        .child(panel),
                ))
            })
    }
}

/// A past broadcast or clip left playing, in the corner while another page is open (like the live mini player).
pub fn mini_player(
    page: Entity<VodPage>,
    root: WeakEntity<Root>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    if page.read(cx).clip_maker.is_some() {
        // The page was left with the clip dialog open: it closes.
        let p = page.clone();
        window.defer(cx, move |window, cx| {
            p.update(cx, |p, cx| p.close_clip_maker(window, cx))
        });
    }
    if page.read(cx).popped.is_some() {
        return div().into_any_element();
    }
    let p = page.read(cx);
    let note: Option<(&str, SharedString)> = match &p.phase {
        Phase::Failed(m) => Some(("triangle-alert", SharedString::from(m.clone()))),
        _ if p.audio_only && p.picture_ready => Some(("music-2", t("quality_audio_only"))),
        _ if p.ended => Some(("refresh-cw", t("player_watch_again"))),
        _ => None,
    };
    let texture = pv::texture(p.player.as_ref()).filter(|_| p.picture_ready && !p.audio_only);
    let waiting = note.is_none() && texture.is_none();
    let target = p.target.clone();
    let progress = p.duration().map(|d| (p.position() / d) as f32);
    let thumbnail = p.info.thumbnail.clone();
    let mut mini = pv::MiniPlayer {
        texture,
        note: note.map(|(icon, text)| (icon.to_string(), text)),
        backdrop: None,
        waiting,
        paused: p.is_paused() || p.ended,
        live: false,
        avatar: p.info.avatar.clone(),
        name: p.info.channel_name.clone(),
        title: p.info.title.clone(),
        progress,
        caption: p.caption.clone(),
        on_pause: {
            let page = page.clone();
            Rc::new(move |cx: &mut App| page.update(cx, |p, cx| p.toggle_pause(cx)))
        },
        on_expand: {
            let root = root.clone();
            Rc::new(move |cx: &mut App| crate::root::go(&root, Route::Vod(target.clone()), cx))
        },
        on_close: Rc::new(move |cx: &mut App| drop(root.update(cx, |r, cx| r.close_player(cx)))),
    };
    if waiting {
        mini.backdrop = images::get(&thumbnail, cx);
    }
    pv::mini_player(mini, window, cx)
}

/// The broadcast time one chat replay fetch covers.
const REPLAY_WINDOW_MS: i64 = 5_000;

/// Every chat message of `[from_ms, to_ms)`, oldest first. Kick's `start_time` history caps at 25 per 5 s, so
/// this pages back from the window's end by `cursor` (Unix µs), 25 at a time.
async fn replay_window(
    channel_id: i64,
    from_ms: i64,
    to_ms: i64,
) -> kciktv_core::Result<Vec<kciktv_core::models::ChatMessage>> {
    let mut cursor = Some((to_ms * 1000).to_string());
    let mut out = Vec::new();
    // A cap, should a page never get older (a few hundred messages per 5 seconds at most).
    for _ in 0..16 {
        let reply = rt::api().chat_history(channel_id, cursor.clone()).await?;
        let oldest = reply
            .raw_messages()
            .iter()
            .filter_map(|m| m.created_at_ms())
            .min();
        out.extend(reply.messages().into_iter().filter(|m| {
            m.created_at_ms()
                .is_some_and(|at| at >= from_ms && at < to_ms)
        }));
        let next = reply.cursor().map(str::to_string);
        let done = oldest.is_none_or(|o| o < from_ms) || next.is_none() || next == cursor;
        if done {
            break;
        }
        cursor = next;
    }
    out.sort_by_key(|m| m.created_at_ms().unwrap_or(0));
    Ok(out)
}

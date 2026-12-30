//! Live previews: a muted, low-quality picture of a live channel with a few lines of its chat (Home hero,
//! stream feed). One plays app-wide, only while drawn; it stops off the UI thread when its target changes, it
//! is no longer drawn, the window is hidden or minimized, or the real player is open.

use crate::system::i18n::t;
use crate::chat::chat_view::ShownBadge;
use crate::player::player_view as pv;
use crate::root::Root;
use crate::{chat::badges, ui::images, system::prefs, system::rt, pages::settings, ui::theme, ui};
use gpui::{
    Animation, AnimationExt, AnyElement, Context, ElementId, FontWeight, Hsla, IntoElement,
    ObjectFit, ParentElement, Render, SharedString, Styled, Task, WeakEntity, Window, div, img,
    prelude::*, px, surface,
};
use kciktv_core::chat::{ChatClient, ChatEvent, ChatListener, ContentPart, Publication};
use kciktv_core::models::{ChannelDetail, ChatMessage};
use kciktv_hls::StopHandle;
use kciktv_player::{AudioOutput, Event, Options, Player, State};
use std::collections::VecDeque;
use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The tallest rendition a preview reads.
const MAX_HEIGHT: i32 = 480;
/// Redraw interval while playing (streams run at 30 fps at most).
const FRAME: Duration = Duration::from_millis(33);
/// Frames shown by re-presenting the scene (texture updated in place) before a full draw rechecks it's on screen.
const PRESENTS_PER_DRAW: u32 = 30;
/// The chat beside a preview shows new lines at most this often: a busy chat brings dozens a second.
const CHAT_EVERY: Duration = Duration::from_millis(250);
/// Not drawn for this long: the page with the preview was left.
const STALE: Duration = Duration::from_millis(600);
/// While it connects (no frames yet): how often to make sure it is still drawn.
const HEARTBEAT: Duration = Duration::from_millis(400);
/// While stopped because of the window or the player: how often to look again.
const RECHECK: Duration = Duration::from_millis(700);
/// Chat lines kept.
pub const CHAT_LINES: usize = 30;
/// A new target's chat history is asked for after this long (rapid flips ask nothing), before the picture's dwell.
const HISTORY_DWELL: Duration = Duration::from_millis(200);
/// Chats of the last few targets, shown at once when one comes back (the hero cycles its slides).
const RECENT_CHATS: usize = 8;
const RECENT_FOR: Duration = Duration::from_secs(180);
/// No picture after this long: the preview gives up (the thumbnail stays).
const NO_PICTURE: Duration = Duration::from_secs(20);

/// Which preview may play; a preview that is no longer the owner stops.
static OWNER: AtomicU64 = AtomicU64::new(0);
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// What a preview needs of a channel (from [`ChannelDetail`]).
#[derive(Clone, Debug)]
pub struct Channel {
    pub slug: String,
    pub playback_url: Option<String>,
    pub chatroom_id: Option<i64>,
    pub channel_id: i64,
    pub mature: bool,
    pub followers: Option<i64>,
    pub following: Option<bool>,
    pub started_at: Option<String>,
    /// The channel's subscriber badges: (months, image), fewest months first.
    pub sub_badges: Vec<(i64, SharedString)>,
}

impl Channel {
    pub fn from_detail(d: &ChannelDetail) -> Channel {
        let live = d.livestream.as_ref().filter(|_| d.is_live());
        Channel {
            slug: d.slug.clone(),
            playback_url: d
                .playback_url
                .clone()
                .filter(|u| !u.is_empty() && d.is_live()),
            chatroom_id: d.chatroom_id(),
            channel_id: d.id,
            mature: live.and_then(|l| l.is_mature).unwrap_or(false),
            followers: d.followers_count,
            following: d.following,
            started_at: live.and_then(|l| l.start_time.clone().or(l.created_at.clone())),
            sub_badges: d
                .subscriber_badge_urls()
                .into_iter()
                .map(|(months, url)| (months, url.into()))
                .collect(),
        }
    }
}

/// Fetches what a preview needs of `slug`.
pub async fn fetch_channel(slug: String) -> Option<Channel> {
    match rt::spawn(async move { rt::api().channel_with_following(&slug).await }).await {
        Some(Ok(detail)) => Some(Channel::from_detail(&detail)),
        Some(Err(e)) => {
            log::debug!("preview channel: {e}");
            None
        }
        None => None,
    }
}

/// The chat of a target left a moment ago (see [`RECENT_CHATS`]).
struct Kept {
    slug: String,
    /// When it was left.
    at: Instant,
    lines: VecDeque<Line>,
    subs: Option<Vec<(i64, SharedString)>>,
}

/// A chat line as the preview shows it.
#[derive(Clone)]
struct Line {
    id: String,
    name: SharedString,
    color: Hsla,
    parts: Vec<ContentPart>,
    /// The badges before the name, as the chat picks them.
    badges: Vec<ShownBadge>,
    /// Came in live (opens with an animation); history lines show at once.
    live: bool,
}

impl Line {
    fn from_message(m: &ChatMessage) -> Option<Line> {
        let sender = m.sender.as_ref()?;
        let name = sender
            .username
            .clone()
            .or(sender.slug.clone())
            .unwrap_or_default();
        if name.is_empty() {
            return None;
        }
        Some(Line {
            id: m.id.clone(),
            name: name.into(),
            color: name_color(sender.color()),
            parts: m.parts(),
            badges: crate::chat::chat_view::shown_badges(sender),
            live: true,
        })
    }
}

fn name_color(hex: Option<&str>) -> Hsla {
    hex.and_then(|h| u32::from_str_radix(h.trim_start_matches('#'), 16).ok())
        .filter(|_| hex.is_some_and(|h| h.trim_start_matches('#').len() == 6))
        .map(|rgb| gpui::rgb(rgb).into())
        .unwrap_or_else(|| theme::accent().into())
}

/// Hands the chat's events to the UI thread.
struct Listener(Mutex<Sender<Publication>>);

impl ChatListener for Listener {
    fn auth_token(&self) -> Option<String> {
        None
    }
    fn user_id(&self) -> i64 {
        0
    }
    fn on_connected(&self) {}
    fn on_disconnected(&self, _: String) {}
    fn on_reconnecting(&self, _: u32, _: u32) {}
    fn on_max_retries_reached(&self) {}
    fn on_subscribed(&self, _: String) {}
    fn on_event(&self, event: Publication) {
        let _ = self.0.lock().unwrap().send(event);
    }
}

/// Why a preview may not play right now.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Blocked {
    /// The setting is off.
    Disabled,
    /// The window is hidden or minimized.
    Window,
    /// The real player (or its mini player) is open.
    Player,
}

pub struct Preview {
    id: u64,
    root: WeakEntity<Root>,
    /// Wait this long on a target before fetching and playing it (rapid flips start nothing).
    dwell: Duration,
    /// The Home hero follows the "live previews" setting; the stream feed is a player the user opened.
    follows_setting: bool,
    /// The channel asked for, and what is known of it.
    slug: Option<String>,
    thumbnail: String,
    channel: Option<Channel>,
    /// Bumped with every target; tasks of older ones stop.
    generation: u64,
    player: Option<Player>,
    stop: Option<StopHandle>,
    events: Option<Receiver<Event>>,
    opened_at: Instant,
    /// The first frame is on the surface.
    ready: bool,
    /// When the first frame came up.
    ready_at: Option<Instant>,
    /// The frame count last drawn.
    frames_seen: u64,
    /// This target failed (no playback, mature, an error): the thumbnail stays.
    failed: bool,
    muted: bool,
    /// The open player decodes sound.
    audio: bool,
    /// Kept stopped by its page (scrolled out of sight); the target stays.
    parked: bool,
    chat: Option<ChatClient>,
    chat_rx: Option<Receiver<Publication>>,
    lines: VecDeque<Line>,
    /// The chat history came back (or failed).
    chat_loaded: bool,
    /// The generation whose chat history is being asked for.
    history_pending: Option<u64>,
    /// The chats of the last targets (see [`RECENT_CHATS`]).
    recent: VecDeque<Kept>,
    /// The target's subscriber badges once known; until then a subscriber badge is blank, not the default star.
    subs: Option<Vec<(i64, SharedString)>>,
    /// The dwell on the target is over: the picture may start (its channel is looked up sooner, with the chat).
    dwelt: bool,
    last_render: Instant,
    /// Asked to redraw at this time and not drawn since; a redraw that never comes means it's off screen.
    asked_at: Option<Instant>,
    hwnd: isize,
    /// The window it was last drawn in, the texture it drew, and the frames shown since by presenting alone.
    window: Option<gpui::AnyWindowHandle>,
    drawn_surface: Option<kciktv_player::SurfaceInfo>,
    presented: u32,
    blocked: Option<Blocked>,
    _driver: Option<Task<()>>,
    /// The picture's corner radius (its box is rounded by the page around it).
    radius: f32,
    /// Shows a spinner while loading (see [`Self::with_spinner`]).
    spinner: bool,
    /// The picture's size as last laid out: the video is cut to it so corners stay round when cropped to fill.
    size: std::rc::Rc<std::cell::Cell<Option<gpui::Size<gpui::Pixels>>>>,
    /// The picture fits or fills as the players' saved choice says (else it always fills).
    follow_fit: bool,
}

impl Preview {
    pub fn new(
        root: WeakEntity<Root>,
        dwell: Duration,
        follows_setting: bool,
        muted: bool,
    ) -> Self {
        Preview {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            root,
            dwell,
            follows_setting,
            slug: None,
            thumbnail: String::new(),
            channel: None,
            generation: 0,
            player: None,
            stop: None,
            events: None,
            opened_at: Instant::now(),
            ready: false,
            frames_seen: 0,
            ready_at: None,
            failed: false,
            muted,
            audio: false,
            parked: false,
            chat: None,
            chat_rx: None,
            lines: VecDeque::new(),
            chat_loaded: false,
            history_pending: None,
            recent: VecDeque::new(),
            subs: None,
            dwelt: false,
            last_render: Instant::now(),
            asked_at: None,
            hwnd: 0,
            window: None,
            drawn_surface: None,
            presented: 0,
            blocked: None,
            _driver: None,
            radius: 0.,
            spinner: false,
            size: Default::default(),
            follow_fit: false,
        }
    }

    /// A small spinner in the middle while the picture is on its way.
    pub fn with_spinner(mut self) -> Self {
        self.spinner = true;
        self
    }

    pub fn with_radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    /// Fits or fills the picture as the players do (the stream feed), instead of always filling.
    pub fn following_fit(mut self) -> Self {
        self.follow_fit = true;
        self
    }

    /// Plays `slug` (over `thumbnail` until the first frame), or nothing; with `known` it starts without the dwell's lookup.
    pub fn set_target(
        &mut self,
        slug: Option<String>,
        thumbnail: &str,
        known: Option<Channel>,
        cx: &mut Context<Self>,
    ) {
        if slug == self.slug {
            if let (Some(k), None) = (known, &self.channel) {
                self.subs = Some(k.sub_badges.clone());
                self.channel = Some(k);
                self.dwelt = true;
                cx.notify();
            }
            return;
        }
        self.halt();
        self.keep_chat();
        self.generation += 1;
        self.slug = slug.clone();
        self.thumbnail = thumbnail.to_string();
        self.channel = None;
        self.failed = false;
        self.chat_loaded = false;
        self.history_pending = None;
        self.dwelt = false;
        // The chat it had a moment ago shows at once (its badges too); its history is asked for again.
        let fresh = |k: &Kept| Some(&k.slug) == slug.as_ref() && k.at.elapsed() < RECENT_FOR;
        let kept = self
            .recent
            .iter()
            .position(fresh)
            .and_then(|at| self.recent.remove(at));
        (self.lines, self.subs) = match kept {
            Some(k) => (k.lines, k.subs),
            None => (VecDeque::new(), None),
        };
        let Some(slug) = slug else {
            cx.notify();
            return;
        };
        if let Some(k) = known.filter(|k| k.slug == slug) {
            self.subs = Some(k.sub_badges.clone());
            self.channel = Some(k);
            self.dwelt = true;
            cx.notify();
            return;
        }
        let generation = self.generation;
        let dwell = self.dwell;
        // The channel is looked up as soon as the chat history is asked for (its subscriber badges come with
        // it); the picture still waits out the dwell.
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(HISTORY_DWELL.min(dwell))
                .await;
            if this
                .read_with(cx, |p, _| p.generation != generation)
                .unwrap_or(true)
            {
                return;
            }
            let found = fetch_channel(slug).await;
            let _ = this.update(cx, |p, cx| {
                if p.generation != generation {
                    return;
                }
                match found {
                    Some(c) => {
                        p.subs = Some(c.sub_badges.clone());
                        p.channel = Some(c);
                    }
                    None => p.failed = true,
                }
                cx.notify();
            });
        })
        .detach();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(dwell).await;
            let _ = this.update(cx, |p, cx| {
                if p.generation == generation {
                    p.dwelt = true;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Keeps the chat of the target being left, for when it comes back.
    fn keep_chat(&mut self) {
        let Some(slug) = self.slug.clone() else {
            return;
        };
        if self.lines.is_empty() {
            return;
        }
        let mut lines = std::mem::take(&mut self.lines);
        // Shown again, they don't open as new lines.
        lines.iter_mut().for_each(|l| l.live = false);
        self.recent.retain(|k| k.slug != slug);
        self.recent.push_back(Kept {
            slug,
            at: Instant::now(),
            lines,
            subs: self.subs.take(),
        });
        while self.recent.len() > RECENT_CHATS {
            self.recent.pop_front();
        }
    }

    /// Asks for the target's chat history before the picture starts, when its channel id is already known.
    pub fn prefetch_chat(&mut self, channel_id: i64, cx: &mut Context<Self>) {
        if channel_id <= 0
            || self.slug.is_none()
            || self.chat_loaded
            || self.history_pending == Some(self.generation)
        {
            return;
        }
        self.history_pending = Some(self.generation);
        let generation = self.generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HISTORY_DWELL).await;
            let current = this
                .read_with(cx, |p, _| p.generation == generation)
                .unwrap_or(false);
            if current {
                let _ = this.update(cx, |p, cx| p.fetch_history(channel_id, cx));
            }
        })
        .detach();
    }

    /// What is known of the target channel (followers, following, …), once looked up.
    pub fn channel(&self) -> Option<&Channel> {
        self.channel.as_ref()
    }

    pub fn set_following(&mut self, following: bool) {
        if let Some(c) = self.channel.as_mut() {
            if let Some(n) = c.followers.as_mut() {
                if c.following != Some(following) {
                    *n = (*n + if following { 1 } else { -1 }).max(0);
                }
            }
            c.following = Some(following);
        }
    }

    /// The picture is up.
    pub fn playing(&self) -> bool {
        self.player.is_some() && self.ready
    }

    /// How long the picture has been up.
    pub fn shown_for(&self) -> Option<Duration> {
        self.ready_at.map(|at| at.elapsed())
    }

    /// On its way to a picture: a channel to show, waiting out the dwell or connecting (not failed, not parked).
    pub fn loading(&self) -> bool {
        self.channel.is_some() && !self.ready && !self.failed && !self.parked
    }

    /// The player is open (maybe still connecting).
    pub fn active(&self) -> bool {
        self.player.is_some()
    }

    pub fn muted(&self) -> bool {
        self.muted
    }

    pub fn set_muted(&mut self, muted: bool, cx: &mut Context<Self>) {
        self.muted = muted;
        if !muted && self.player.is_some() && !self.audio {
            // Opened without sound: reopen with it (the next draw starts it again).
            self.halt();
        } else if let Some(p) = &self.player {
            p.set_muted(muted);
        }
        cx.notify();
    }

    /// Parks the preview (stopped, target kept) or lets it play again.
    pub fn set_parked(&mut self, parked: bool, cx: &mut Context<Self>) {
        if parked == self.parked {
            return;
        }
        self.parked = parked;
        if parked {
            if self.player.is_some() {
                log::debug!(
                    "preview {}: parked",
                    self.slug.as_deref().unwrap_or_default()
                );
            }
            self.halt();
        }
        cx.notify();
    }

    /// The playing stream, taken out to go on in the watch page (`None` before its first picture); leaves the preview stopped.
    pub fn take_live(&mut self) -> Option<crate::player::watch::Bridge> {
        if !self.ready || self.failed {
            return None;
        }
        let slug = self.channel.as_ref()?.slug.clone();
        let player = self.player.take()?;
        let stop = self.stop.take();
        self.halt();
        Some(crate::player::watch::Bridge { slug, player, stop })
    }

    /// Stops the player and the chat (off the UI thread); the target stays, so drawing it again starts it again.
    fn halt(&mut self) {
        pv::stop_player(self.player.take(), self.stop.take());
        self.events = None;
        self.ready = false;
        self.ready_at = None;
        self.chat = None;
        self.chat_rx = None;
        self._driver = None;
        if OWNER.load(Ordering::Acquire) == self.id {
            OWNER.store(0, Ordering::Release);
        }
    }

    fn blocked(&self, cx: &gpui::App) -> Option<Blocked> {
        if self.follows_setting && !prefs::live_previews() {
            return Some(Blocked::Disabled);
        }
        if self
            .root
            .upgrade()
            .is_some_and(|r| r.read(cx).watching().is_some() || r.read(cx).vod_mini().is_some())
        {
            return Some(Blocked::Player);
        }
        if !window_shown(self.hwnd) {
            return Some(Blocked::Window);
        }
        None
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        let Some(channel) = self.channel.clone() else {
            return;
        };
        let Some(url) = channel.playback_url.clone() else {
            log::debug!("preview {}: not live", channel.slug);
            self.failed = true;
            return;
        };
        if channel.mature && !pv::mature_allowed(&channel.slug) {
            log::debug!("preview {}: mature, not previewed", channel.slug);
            self.failed = true;
            return;
        }
        log::debug!("preview {}: starting", channel.slug);
        // Any other preview stops (it sees it is no longer the owner).
        OWNER.store(self.id, Ordering::Release);
        let reader = kciktv_hls::open_live(&url, MAX_HEIGHT, kciktv_hls::LiveCallbacks::default());
        self.stop = Some(reader.stop_handle());
        let saved = settings::get();
        // Sound is always decoded (only one preview plays at a time), so unmuting is instant: no reopening.
        self.audio = true;
        let options = Options {
            audio: if self.audio {
                AudioOutput::Default
            } else {
                AudioOutput::Disabled
            },
            min_buffer: Duration::from_millis(saved.live_buffer_ms.clamp(300, 10_000)),
            volume: saved.volume,
            muted: self.muted,
            ..Default::default()
        };
        let player = Player::open_reader(Box::new(reader) as Box<dyn Read + Send>, options);
        self.events = player.events();
        self.player = Some(player);
        self.opened_at = Instant::now();
        self.ready = false;
        self.start_chat(&channel, cx);
        self.drive(cx);
    }

    fn start_chat(&mut self, channel: &Channel, cx: &mut Context<Self>) {
        let Some(chatroom) = channel.chatroom_id else {
            return;
        };
        let (tx, rx) = channel_pair();
        let client = ChatClient::new(rt::handle(), rt::http(), Arc::new(Listener(Mutex::new(tx))));
        client.connect();
        client.subscribe_to_chat(chatroom);
        self.chat = Some(client);
        self.chat_rx = Some(rx);
        if self.chat_loaded || self.history_pending == Some(self.generation) {
            return;
        }
        self.history_pending = Some(self.generation);
        self.fetch_history(channel.channel_id, cx);
    }

    /// Asks for the chat history of the current target; it goes before the live lines that came first.
    fn fetch_history(&mut self, channel_id: i64, cx: &mut Context<Self>) {
        let generation = self.generation;
        let fetch = rt::spawn(async move { rt::api().chat_history(channel_id, None).await });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |p, cx| {
                if p.generation != generation {
                    return;
                }
                p.chat_loaded = true;
                p.history_pending = None;
                if let Some(Ok(history)) = result {
                    // Displayable and oldest first; the messages sit under `data` (the top-level list is empty).
                    let messages = history.messages();
                    let mut lines: VecDeque<Line> = messages
                        .iter()
                        .rev()
                        .take(CHAT_LINES)
                        .rev()
                        .filter_map(Line::from_message)
                        .map(|l| Line { live: false, ..l })
                        .collect();
                    // Live lines that came in first stay after the history (the kept ones it replaces).
                    for line in p.lines.drain(..).filter(|l| l.live) {
                        if !lines.iter().any(|l| l.id == line.id) {
                            lines.push_back(line);
                        }
                    }
                    while lines.len() > CHAT_LINES {
                        lines.pop_front();
                    }
                    p.lines = lines;
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Follows the player and the chat while the preview plays.
    fn drive(&mut self, cx: &mut Context<Self>) {
        let generation = self.generation;
        self._driver = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(FRAME).await;
                let go_on = this
                    .update(cx, |p, cx| p.tick(generation, cx))
                    .unwrap_or(false);
                if !go_on {
                    return;
                }
            }
        }));
    }

    /// One step of [`Self::drive`]; false ends it.
    fn tick(&mut self, generation: u64, cx: &mut Context<Self>) -> bool {
        if generation != self.generation || self.player.is_none() {
            return false;
        }
        let mut changed = false;
        // New chat lines: only the chat view draws them (the page around the preview is not drawn for them).
        let mut chat_changed = false;
        if let Some(events) = &self.events {
            for event in events.try_iter() {
                match event {
                    Event::FirstPicture => {
                        self.ready = true;
                        self.ready_at.get_or_insert_with(Instant::now);
                        changed = true;
                    }
                    Event::State(State::Error(e)) => {
                        log::debug!("preview {}: {e}", self.slug.as_deref().unwrap_or(""));
                        self.failed = true;
                    }
                    Event::State(State::Ended) => self.failed = true,
                    _ => {}
                }
            }
        }
        if !self.ready && self.opened_at.elapsed() > NO_PICTURE {
            self.failed = true;
        }
        if self.failed {
            self.halt();
            cx.notify();
            return false;
        }
        if let Some(rx) = &self.chat_rx {
            for publication in rx.try_iter() {
                if let ChatEvent::Message(m) = ChatEvent::from_publication(&publication) {
                    if let Some(line) = Line::from_message(&m) {
                        self.lines.push_back(line);
                        if self.lines.len() > CHAT_LINES {
                            self.lines.pop_front();
                        }
                        chat_changed = true;
                    }
                }
            }
        }
        let stale = self.asked_at.is_some_and(|at| at.elapsed() > STALE);
        let not_owner = OWNER.load(Ordering::Acquire) != self.id;
        if stale || not_owner {
            log::debug!(
                "preview {}: stopped ({})",
                self.slug.as_deref().unwrap_or(""),
                if stale {
                    "not drawn"
                } else {
                    "another took over"
                }
            );
            // The page was left, or another preview took over: drawing this one again starts it again.
            self.halt();
            return false;
        }
        if let Some(why) = self.blocked(cx) {
            log::debug!(
                "preview {}: stopped ({why:?})",
                self.slug.as_deref().unwrap_or("")
            );
            self.halt();
            self.recheck(why, cx);
            cx.notify();
            return false;
        }
        // A new frame on the texture (looked at every tick, so at most ~30 times a second).
        let frames = self
            .player
            .as_ref()
            .map(|p| p.shared.frames.load(Ordering::Relaxed))
            .unwrap_or(0);
        let mut new_frame = false;
        if frames != self.frames_seen {
            self.frames_seen = frames;
            new_frame = self.ready;
        }
        // While it connects nothing else asks for a redraw: one now and then tells whether it is still on screen.
        if !self.ready && self.last_render.elapsed() > HEARTBEAT {
            changed = true;
        }
        if !changed && new_frame {
            // The texture drawn last time took the frame: the scene as it was, shown again, is enough.
            let same_texture = self.drawn_surface.is_some()
                && self.player.as_ref().and_then(|p| p.surface()) == self.drawn_surface;
            match self
                .window
                .filter(|_| same_texture && self.presented < PRESENTS_PER_DRAW)
            {
                Some(window) => {
                    self.presented += 1;
                    let _ = cx.update_window(window, |_, window, _| window.request_present());
                }
                None => changed = true,
            }
        }
        if changed {
            self.asked_at.get_or_insert_with(Instant::now);
            cx.notify();
        } else if chat_changed {
            cx.emit(ChatLines);
        }
        true
    }

    /// Stopped for the window or the player: draws again once that is over (restarting it if still on screen).
    fn recheck(&mut self, why: Blocked, cx: &mut Context<Self>) {
        self.blocked = Some(why);
        let generation = self.generation;
        self._driver = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(RECHECK).await;
                let done = this
                    .update(cx, |p, cx| {
                        if p.generation != generation {
                            return true;
                        }
                        let now = p.blocked(cx);
                        if now.is_none() || now == Some(Blocked::Disabled) {
                            p.blocked = None;
                            cx.notify();
                            return true;
                        }
                        false
                    })
                    .unwrap_or(true);
                if done {
                    return;
                }
            }
        }));
    }

    /// A digest of what [`Preview::chat_panel`] shows.
    fn chat_state(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for line in &self.lines {
            line.id.hash(&mut h);
        }
        (
            self.active(),
            self.channel.is_some(),
            self.subs.is_some(),
            self.failed,
        )
            .hash(&mut h);
        h.finish()
    }

    /// The preview's chat lines; `titled`: with its own small title (none under a panel's header).
    pub fn chat_panel(&self, id: &str, titled: bool, cx: &mut gpui::App) -> AnyElement {
        // Bottom-aligned: what does not fit leaves at the top, cut by the panel.
        let mut list = div()
            .flex()
            .flex_col()
            .justify_end()
            .flex_1()
            .min_h_0()
            .overflow_hidden();
        if self.lines.is_empty() {
            let waiting = self.active() || (self.channel.is_some() && !self.failed);
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_xs()
                    .text_color(pv::white(0.6))
                    // A still mark, not a spinner: a quiet chat may wait for minutes, and a spinner over the picture
                    // would redraw the window (and its blur) at the display's rate all along.
                    .when(waiting, |d| {
                        d.child(ui::icon("ellipsis", 13.).text_color(pv::white(0.6)))
                    })
                    .child(t("chat_preview_waiting")),
            );
        }
        let subs = self.subs.as_deref();
        for line in &self.lines {
            list = list.child(chat_line(id, line, subs, cx));
        }
        div()
            .flex()
            .flex_col()
            .gap(px(theme::S2))
            .size_full()
            .when(titled, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(pv::white(0.85))
                        .child(ui::icon("message-square", 13.).text_color(theme::accent()))
                        .child(t("chat_title")),
                )
            })
            .child(list)
            .into_any_element()
    }
}

/// New lines in a preview's chat (its [`ChatView`] draws them).
pub struct ChatLines;

impl gpui::EventEmitter<ChatLines> for Preview {}

/// A preview's chat as a cached view: redrawn when a line comes, not with every picture frame.
pub struct ChatView {
    preview: WeakEntity<Preview>,
    id: &'static str,
    drawn: u64,
    /// When it was last told to redraw, and whether a redraw waits (lines come faster than [`CHAT_EVERY`]).
    told: Instant,
    waiting: bool,
    /// Its own small title (off under a panel that has a header).
    titled: bool,
    _observe: gpui::Subscription,
    _lines: gpui::Subscription,
}

impl ChatView {
    pub fn new(preview: &gpui::Entity<Preview>, id: &'static str, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(preview, |chat: &mut ChatView, preview, cx| {
            chat.follow(&preview, cx)
        });
        let lines = cx.subscribe(
            preview,
            |chat: &mut ChatView, preview, _: &ChatLines, cx| chat.follow(&preview, cx),
        );
        ChatView {
            preview: preview.downgrade(),
            id,
            drawn: 0,
            told: Instant::now(),
            waiting: false,
            titled: true,
            _observe: observe,
            _lines: lines,
        }
    }

    /// Without its own title (its panel has a header).
    pub fn untitled(mut self) -> Self {
        self.titled = false;
        self
    }

    /// Redraws when the preview's chat changed, at most every [`CHAT_EVERY`].
    fn follow(&mut self, preview: &gpui::Entity<Preview>, cx: &mut Context<Self>) {
        let chat = self;
        {
            let state = preview.read(cx).chat_state();
            if state == chat.drawn {
                return;
            }
            chat.drawn = state;
            let since = chat.told.elapsed();
            if since >= CHAT_EVERY {
                chat.told = Instant::now();
                cx.notify();
            } else if !chat.waiting {
                chat.waiting = true;
                cx.spawn(async move |chat, cx| {
                    cx.background_executor().timer(CHAT_EVERY - since).await;
                    let _ = chat.update(cx, |chat, cx| {
                        chat.waiting = false;
                        chat.told = Instant::now();
                        cx.notify();
                    });
                })
                .detach();
            }
        }
    }
}

impl Render for ChatView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let id = self.id;
        let Some(preview) = self.preview.upgrade() else {
            return div().into_any_element();
        };
        let titled = self.titled;
        let panel = preview.update(cx, |p, cx| p.chat_panel(id, titled, cx));
        // Fades in on its first draw, inside the view (see `kit::rise_in`).
        div()
            .size_full()
            .child(panel)
            .with_animation(
                ElementId::Name(format!("{id}-in").into()),
                Animation::new(Duration::from_millis(300)).with_easing(gpui::ease_in_out),
                |d, t| d.opacity(t),
            )
            .into_any_element()
    }
}

fn channel_pair() -> (Sender<Publication>, Receiver<Publication>) {
    channel()
}

/// How tall a new chat line may be at the end of its opening (a few wrapped lines).
const LINE_GROW: f32 = 84.;

/// Badges in a preview's chat line.
const BADGE: f32 = 14.;

/// One chat line: the badges, the name in its color, then the words and emotes, wrapping.
fn chat_line(
    id: &str,
    line: &Line,
    subs: Option<&[(i64, SharedString)]>,
    cx: &mut gpui::App,
) -> AnyElement {
    let mut row = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(3.))
        .text_xs()
        .line_height(px(18.))
        .text_color(pv::white(0.92));
    // As the chat picks them (kick.com's order and number). Still pictures: a moving badge would redraw the
    // chat at its frame rate.
    let size = px(BADGE);
    for badge in &line.badges {
        let drawn = match badge {
            ShownBadge::Global(name, url) => match name.as_str() {
                "verified" | "staff" | "og" | "sidekick" | "bot" => {
                    badges::badge(name, None, None, size, cx)
                }
                "sub_gifter" if url.is_none() => badges::badge(name, None, None, size, cx),
                _ => url
                    .as_ref()
                    .and_then(|url| badges::badge(name, None, Some(url), size, cx)),
            },
            // A subscriber badge: the channel's own once known and loaded, a blank its size until then (never
            // the default star turning into it); the default only for a channel without its own.
            ShownBadge::Role(kind, count) if kind == "subscriber" => match subs {
                None => Some(div().size(size).flex_shrink_0().into_any_element()),
                Some(subs) => {
                    let months = count.unwrap_or(1);
                    match subs.iter().rev().find(|(m, _)| *m <= months) {
                        Some((_, url)) => badges::badge_settled(kind, *count, url, size, cx),
                        None => badges::badge(kind, *count, None, size, cx),
                    }
                }
            },
            ShownBadge::Role(kind, count) => badges::badge(kind, *count, None, size, cx),
        };
        if let Some(badge) = drawn {
            row = row.child(badge);
        }
    }
    row = row.child(
        div()
            .font_weight(FontWeight::BOLD)
            .text_color(line.color)
            .child(format!("{}:", line.name)),
    );
    for part in &line.parts {
        match part {
            ContentPart::Text(text) => {
                for word in text.split_whitespace() {
                    row = row.child(word.to_string());
                }
            }
            ContentPart::Emote { name, url, .. } => {
                // A small still of it: the moving original would be decoded whole, every frame at full size.
                row = row.child(match images::still(url, 18., cx) {
                    Some(image) => img(image)
                        .h(px(18.))
                        .max_w(px(54.))
                        .object_fit(ObjectFit::Contain)
                        .into_any_element(),
                    // Its name only when the picture can't be had; else a box its size until it lands.
                    None if images::failed(url) => div().child(name.clone()).into_any_element(),
                    None => div()
                        .size(px(18.))
                        .rounded(px(4.))
                        .bg(pv::white(0.08))
                        .into_any_element(),
                });
            }
        }
    }
    // A new line opens from nothing at the bottom (the lines above slide up with it) and fades in. The gap is
    // its own padding so that it opens with it too.
    let line_box = div().flex_none().pt(px(6.)).child(row);
    if !line.live {
        return line_box.into_any_element();
    }
    line_box
        .with_animation(
            ElementId::Name(format!("{id}-{}", line.id).into()),
            Animation::new(Duration::from_millis(320)).with_easing(gpui::ease_out_quint()),
            |d, t| {
                if t < 1. {
                    d.max_h(px(t * LINE_GROW)).overflow_hidden().opacity(t)
                } else {
                    d
                }
            },
        )
        .into_any_element()
}

impl Drop for Preview {
    fn drop(&mut self) {
        self.halt();
    }
}

impl Render for Preview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.last_render = Instant::now();
        self.asked_at = None;
        self.hwnd = window_handle(window);
        self.window = Some(window.window_handle());
        self.presented = 0;
        if self.player.is_none()
            && !self.failed
            && !self.parked
            && self.dwelt
            && self.channel.is_some()
        {
            match self.blocked(cx) {
                None => {
                    self.blocked = None;
                    self.start(cx);
                }
                Some(why) if self.blocked.is_none() && why != Blocked::Disabled => {
                    self.recheck(why, cx)
                }
                _ => {}
            }
        }
        let texture = if self.ready {
            pv::texture(self.player.as_ref())
        } else {
            None
        };
        self.drawn_surface = texture
            .as_ref()
            .and_then(|_| self.player.as_ref().and_then(|p| p.surface()));
        let radius = px(self.radius);
        let probe = self.size.clone();
        let mut layer = div()
            .absolute()
            .inset_0()
            .size_full()
            .overflow_hidden()
            .child(
                gpui::canvas(
                    move |bounds, _, _| probe.set(Some(bounds.size)),
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0()
                .size_full(),
            );
        if let Some(texture) = texture {
            let fit = if self.follow_fit {
                pv::video_fit()
            } else {
                ObjectFit::Cover
            };
            let mut picture = surface(texture.texture)
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(fit)
                .rounded(radius);
            if let Some(size) = self.size.get().filter(|_| self.radius > 0.) {
                picture = picture.visible_part(gpui::Bounds {
                    origin: gpui::point(px(0.), px(0.)),
                    size,
                });
            }
            layer = layer.child(picture);
            // The thumbnail over it fades out: the picture comes up from the still.
            if let Some(image) = images::get(&self.thumbnail, cx) {
                layer = layer.child(
                    img(image)
                        .absolute()
                        .inset_0()
                        .size_full()
                        .rounded(radius)
                        .object_fit(ObjectFit::Cover)
                        .with_animation(
                            ("preview-reveal", self.generation as usize),
                            Animation::new(Duration::from_millis(500))
                                .with_easing(gpui::ease_in_out),
                            |d, t| d.opacity(1. - t),
                        ),
                );
            }
        } else if self.spinner && self.blocked.is_none() && self.loading() {
            layer = layer.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .size(px(40.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(pv::black(0.55))
                            .child(ui::spinner(("preview-loading", self.id as usize), 20.)),
                    ),
            );
        }
        layer
    }
}

/// A small round mute button for a preview: smoked glass, so it reads over the picture.
pub fn mute_button(id: impl Into<ElementId>, muted: bool) -> gpui::Stateful<gpui::Div> {
    let tip = if muted {
        t("pip_action_unmute")
    } else {
        t("pip_action_mute")
    };
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(34.))
        .rounded_full()
        .bg(gpui::linear_gradient(
            180.,
            gpui::linear_color_stop(theme::alpha(0x242424, 0.62), 0.),
            gpui::linear_color_stop(theme::alpha(0x0d0d0d, 0.74), 1.),
        ))
        .border_1()
        .border_color(theme::ink(0.18))
        .cursor_pointer()
        .hover(|s| {
            s.bg(theme::alpha(0x323232, 0.85))
                .border_color(theme::ink(0.28))
        })
        .active(|s| s.bg(theme::alpha(0x3d3d3d, 0.9)))
        .child(ui::icon(if muted { "volume-x" } else { "volume-2" }, 16.).text_color(gpui::white()))
        .tooltip(move |window, cx| {
            gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
        })
}

fn window_handle(window: &Window) -> isize {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(handle) = HasWindowHandle::window_handle(window) {
            if let RawWindowHandle::Win32(h) = handle.as_raw() {
                return h.hwnd.get();
            }
        }
    }
    let _ = window;
    0
}

/// The window is on screen (not hidden to the tray, not minimized).
fn window_shown(hwnd: isize) -> bool {
    #[cfg(windows)]
    if hwnd != 0 {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindowVisible};
        let hwnd = HWND(hwnd as *mut _);
        // SAFETY: our own window; these only read its state.
        return unsafe { IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() };
    }
    let _ = hwnd;
    true
}

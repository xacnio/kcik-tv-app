//! A channel's live chat panel: the core's Centrifugo client delivers pushes on a tokio thread, decoded there
//! into [`ChatEvent`]s and drained by the window a few times a second. Lines are tokenized once on arrival and
//! kept behind `Arc`s; only the visible ones are drawn.

/// `tx!("key", "English")`: the UI text for `key`; the English is the source for `apps/desktop/i18n/desktop.*.json`.
macro_rules! tx {
    ($key:literal, $en:literal) => {
        $crate::system::i18n::t($key)
    };
}

/// [`tx!`] with Android-style placeholders (`%s`, `%1$d`) filled from the arguments.
macro_rules! txf {
    ($key:literal, $en:literal, $($arg:expr),+ $(,)?) => {
        $crate::system::i18n::tf($key, &[$(&$arg as &dyn std::fmt::Display),+])
    };
}

mod avatars;
mod celebrate;
mod channel_tools;
mod clips;
mod commands;
mod composer;
pub(crate) mod confirm;
pub mod dock;
mod entry;
mod ext_buttons;
mod extras;
mod feed;
mod find;
mod floating;
pub(crate) mod frames;
mod kicks_pile;
mod leaderboard;
mod line;
pub mod links;
mod live;
mod live_strip;
mod modtools;
mod more_menu;
pub(crate) mod notify;
mod prefs;
mod sheets;
pub(crate) mod state;
mod store;
pub mod stream_editor;
pub mod unban;
mod transcript;
mod xban;

use crate::system::i18n::t;
use crate::root::{Root, Route, go};
use crate::{ui::images, system::rt, account::session, pages::settings, ui::theme, ui, ui::widgets};
use gpui::{
    ClickEvent, Context, Entity, FontWeight, IntoElement, ListAlignment, ListState, ParentElement,
    SharedString, Styled, Subscription, WeakEntity, Window, div, list, prelude::*, px,
};
use gpui_component::input::{InputEvent, InputState};
use kciktv_core::api_account::ReplyTarget;
use kciktv_core::api_chat::{
    BanItem, ChannelMe, ChannelUser, ChatIdentity, ExtraEvent, FeedEntry, Gift, GiftEvent, Poll,
    Prediction, PredictionVote, Redemption, Reward,
};
use kciktv_core::chat::events::{ChatEvent, ChatMode, ContentPart};
use kciktv_core::chat::{ChatClient, ChatListener, Publication};
use kciktv_core::format::now_ms;
use kciktv_core::models::{ChatMessage, ChatroomInfo, EmoteCategory};
use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Lines kept (older ones scroll away for good).
const KEEP: usize = 500;
/// How often new lines redraw the panel while they can't be seen (scrolled up, a sheet open).
const HIDDEN_REDRAW: Duration = Duration::from_millis(750);
/// Lines per second above which new lines stop animating in.
const BUSY_LINES_PER_S: u32 = 5;
/// Not drawn for this long, the emote clock rests: it looks in this often (a new moving emote starts within it).
const EMOTE_CLOCK_IDLE_AFTER: Duration = Duration::from_secs(1);
const EMOTE_CLOCK_IDLE: Duration = Duration::from_millis(250);
/// The least time between batches of new lines in a busy chat, in ms.
const BUSY_REFRESH_MS: u64 = 250;
/// Kick's message length limit.
const MAX_LEN: usize = 500;
/// How long a closed drawer takes to sink back into the composer.
const DRAWER_CLOSE_MS: u64 = 180;
const MENTION: u32 = 0x00f2ff;
/// How long a new line may wait for its emotes before it shows anyway (with boxes for those).
const EMOTE_HOLD: Duration = Duration::from_millis(700);

/// A piece of a message, ready to draw.
#[derive(Clone, Debug)]
pub enum Token {
    Word(SharedString),
    /// `@name`, and whether it names the signed-in user.
    Mention(SharedString, bool),
    /// Shown text and the link it opens.
    Link(SharedString, SharedString),
    Emote {
        name: SharedString,
        url: SharedString,
    },
}

fn tokenize(parts: &[ContentPart], me: Option<&str>) -> Arc<[Token]> {
    let mut out = Vec::new();
    for part in parts {
        match part {
            ContentPart::Text(text) => {
                for word in text.split_whitespace() {
                    if let Some(url) = links::link_in(word) {
                        out.push(Token::Link(
                            SharedString::from(word.to_string()),
                            url.into(),
                        ));
                    } else if word.len() > 1 && word.starts_with('@') {
                        let bare = word
                            .trim_end_matches([',', '.', '!', '?', ':'])
                            .trim_start_matches('@');
                        let at_me = me.is_some_and(|me| bare.eq_ignore_ascii_case(me));
                        out.push(Token::Mention(SharedString::from(word.to_string()), at_me));
                    } else {
                        out.push(Token::Word(SharedString::from(word.to_string())));
                    }
                }
            }
            ContentPart::Emote { name, url, .. } => out.push(Token::Emote {
                name: name.clone().into(),
                url: url.clone().into(),
            }),
        }
    }
    out.into()
}

/// A badge a chat line shows: a role badge (type, count: months for `subscriber`) or a global one (`badges_v2`).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ShownBadge {
    Role(String, Option<i64>),
    Global(String, Option<SharedString>),
}

/// Badges a chat line shows at most (kick.com's `maxBadgeCount`).
pub(crate) const MAX_BADGES: usize = 4;

/// The badges a chat line shows, as kick.com picks them: role badges, then global ones by `sort_order`, at most [`MAX_BADGES`].
pub(crate) fn shown_badges(sender: &kciktv_core::models::ChatSender) -> Vec<ShownBadge> {
    let roles = sender
        .badges()
        .iter()
        .map(|b| (ShownBadge::Role(b.badge_type.clone(), b.count), b.sort_order));
    let globals = sender
        .badges_v2()
        .iter()
        .filter(|b| b.selected != Some(false))
        .filter_map(|b| {
            let name = b.name.clone().unwrap_or_default();
            let url = b
                .image_url
                .clone()
                .filter(|u| !u.is_empty())
                .map(SharedString::from);
            (!name.is_empty() || url.is_some())
                .then_some((ShownBadge::Global(name, url), b.sort_order))
        });
    let mut all: Vec<_> = roles.chain(globals).collect();
    // Stable, like the page's sort: equal (or missing) orders keep their place.
    all.sort_by_key(|(_, order)| order.unwrap_or(i64::MAX));
    all.into_iter()
        .take(MAX_BADGES)
        .map(|(badge, _)| badge)
        .collect()
}

/// A sender's selected global badges, in order, each with its image (built-in art is picked when drawing).
pub(crate) fn badges_v2(sender: &kciktv_core::models::ChatSender) -> Vec<(String, Option<SharedString>)> {
    let mut picked: Vec<&kciktv_core::models::ChatBadgeV2> = sender
        .badges_v2()
        .iter()
        .filter(|b| b.selected == Some(true))
        .collect();
    picked.sort_by_key(|b| b.sort_order.unwrap_or(i64::MAX));
    picked
        .into_iter()
        .filter_map(|b| {
            let name = b.name.clone().unwrap_or_default();
            let url = b
                .image_url
                .clone()
                .filter(|u| !u.is_empty())
                .map(SharedString::from);
            (!name.is_empty() || url.is_some()).then_some((name, url))
        })
        .collect()
}

/// A system line's look: accent colour and icon.
#[derive(Clone, Copy, Debug)]
pub struct SystemStyle {
    pub icon: &'static str,
}

/// Where your own message is (others' are always `Sent`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SendStatus {
    #[default]
    Sent,
    Sending,
    Failed,
}

#[derive(Clone, Debug, Default)]
pub struct ChatLine {
    /// Unique per panel (element ids, animations).
    pub seq: u64,
    pub id: String,
    pub name: SharedString,
    /// The sender's slug, for the user card.
    pub slug: String,
    pub sender_id: i64,
    pub color: Option<String>,
    /// Role badges: type and count (months for `subscriber`).
    pub badges: Vec<(String, Option<i64>)>,
    pub parts: Vec<ContentPart>,
    pub tokens: Arc<[Token]>,
    /// The plain text (emotes as names), for notices, copying and the mentions inbox.
    pub plain: SharedString,
    /// The raw text (with emote tags), for replies.
    pub content: String,
    /// Sent at (ms), or when it arrived; and as `HH:MM` / `HH:MM:SS`.
    pub ms: i64,
    pub time: SharedString,
    pub time_s: SharedString,
    /// The message this one answers: `↪ @name: text`.
    pub reply: Option<SharedString>,
    /// What the reply header draws: the answered message's id (a click jumps to it), its sender, and its text.
    pub reply_id: Option<String>,
    pub reply_who: SharedString,
    pub reply_tokens: Arc<[Token]>,
    /// Mentions the signed-in user, or replies to a message of theirs received here.
    pub mention: bool,
    /// What I wrote, when this answers a message of mine received here (see [`ChatLine::settle_reply`]).
    pub reply_to_me: Option<SharedString>,
    pub deleted: bool,
    /// Removed by Kick's AI moderation, and the rules it broke (shown with the struck-out text).
    pub ai_moderated: bool,
    pub violated_rules: Vec<String>,
    /// Kick's global badges (`badges_v2`, selected ones in order): name and image.
    pub badges_v2: Vec<(String, Option<SharedString>)>,
    /// The badges drawn before the name, in kick.com's order and number (see [`shown_badges`]).
    pub shown: Vec<ShownBadge>,
    /// Your own message on its way (sent optimistically, see `send`).
    pub status: SendStatus,
    /// The reference sent with your message: its echo on the socket carries it back.
    pub message_ref: Option<String>,
    /// What a failed message needs to be sent again (its reply target).
    pub retry_reply: Option<ReplyTarget>,
    /// The row after a moderator cleared the chat: restores this many cleared lines.
    pub restore: Option<usize>,
    /// A celebration shared to chat (`celebration` messages): its kind and month count.
    pub celebration: Option<(String, i64)>,
    /// The "loading older messages" row at the top of the list.
    pub loader: bool,
    /// A notice (sub, ban, clear) rather than a message.
    pub notice: bool,
    /// A styled event line (sub, gift, Kicks, host, reward).
    pub system: Option<SystemStyle>,
    /// Kicks sent in chat: drawn as the gift's card (the picture, who sent it, their message, how many).
    pub kicks: Option<Arc<kciktv_core::api_chat::GiftEvent>>,
    /// A channel points reward redeemed: drawn as the reward's card.
    pub reward: Option<Arc<kciktv_core::api_chat::RewardRedeemed>>,
    /// The people an event line names (bold there, and a click opens their card).
    pub event_names: Vec<String>,
    /// Always 1: an emote combo is its own pill ([`Combo`]).
    pub combo: u32,
    /// When it arrived live (history lines have none): fades in.
    arrived: Option<Instant>,
    /// The message as Kick sent it (pinning needs it back).
    raw: Option<Arc<ChatMessage>>,
}

impl ChatLine {
    fn from_message(m: &ChatMessage) -> ChatLine {
        let me = session::user()
            .map(|u| u.username.to_lowercase())
            .filter(|u| !u.is_empty());
        let sender = m.sender.as_ref();
        let reply = m.reply();
        // A reply's quoted sender is the replier's own claim: it only counts once settled (`settle_reply`).
        let mention = me
            .as_ref()
            .is_some_and(|me| m.content.to_lowercase().contains(&format!("@{me}")));
        let name = sender
            .map(|s| s.display_name().to_string())
            .unwrap_or_default();
        let parts = m.parts();
        let ms = m.created_at_ms().unwrap_or_else(now_ms);
        ChatLine {
            id: m.id.clone(),
            slug: sender
                .and_then(|s| s.slug.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| name.to_lowercase()),
            name: name.into(),
            sender_id: sender.and_then(|s| s.id).unwrap_or(0),
            color: sender.and_then(|s| s.color()).map(str::to_string),
            badges: sender
                .map(|s| {
                    s.badges()
                        .iter()
                        .map(|b| (b.badge_type.clone(), b.count))
                        .collect()
                })
                .unwrap_or_default(),
            tokens: tokenize(&parts, me.as_deref()),
            plain: line::plain(&parts).into(),
            parts,
            content: m.content.clone(),
            ms,
            time: line::local_time(ms, false).into(),
            time_s: line::local_time(ms, true).into(),
            reply_id: reply
                .as_ref()
                .and_then(|r| r.message_id.clone())
                .filter(|id| !id.is_empty()),
            reply_who: reply
                .as_ref()
                .and_then(|r| r.sender.as_ref())
                .map(|s| s.display_name().to_string())
                .unwrap_or_default()
                .into(),
            reply_tokens: tokenize(
                &reply
                    .as_ref()
                    .map(|r| {
                        kciktv_core::chat::tokenize_content(
                            r.content.as_deref().unwrap_or_default(),
                        )
                    })
                    .unwrap_or_default(),
                me.as_deref(),
            ),
            reply: reply.map(|r| {
                let who = r
                    .sender
                    .as_ref()
                    .map(|s| s.display_name().to_string())
                    .unwrap_or_default();
                let text = line::plain(&kciktv_core::chat::tokenize_content(
                    &r.content.unwrap_or_default(),
                ));
                format!("@{who}: {text}").into()
            }),
            badges_v2: sender.map(badges_v2).unwrap_or_default(),
            shown: sender.map(shown_badges).unwrap_or_default(),
            message_ref: m.message_ref().map(str::to_string),
            celebration: (m.kind() == kciktv_core::models::MessageKind::Celebration)
                .then(|| m.celebration())
                .flatten()
                .map(|c| {
                    (
                        c.celebration_type.clone().unwrap_or_default(),
                        c.total_months.unwrap_or(1).max(1),
                    )
                }),
            mention,
            combo: 1,
            raw: Some(Arc::new(m.clone())),
            ..Default::default()
        }
    }

    /// Kick's reply quote (`original_message`, `original_sender`) is whatever the replier's client sent, so it
    /// may name anyone and say anything. With the answered message received here, its own sender and text
    /// replace the quote, and only then may the reply count as one to me.
    fn settle_reply(&mut self, original: Original) {
        self.reply = Some(format!("@{}: {}", original.name, original.plain).into());
        self.reply_who = original.name;
        self.reply_tokens = original.tokens;
        if original.mine {
            self.mention = true;
            self.reply_to_me = Some(original.plain);
        }
    }

    /// Your own message, shown at once while it is sent (`status` Sending).
    fn local(
        text: &str,
        message_ref: &str,
        reply: Option<&ReplyTarget>,
        look: Option<&ChatLine>,
    ) -> ChatLine {
        let user = session::user();
        let name = user
            .as_ref()
            .map(|u| u.username.clone())
            .unwrap_or_default();
        let me = Some(name.to_lowercase()).filter(|n| !n.is_empty());
        let parts =
            kciktv_core::chat::tokenize_content(&kciktv_core::format::collapse_newlines(text));
        let ms = now_ms();
        ChatLine {
            id: format!("local_{message_ref}"),
            slug: look
                .map(|l| l.slug.clone())
                .unwrap_or_else(|| name.to_lowercase()),
            sender_id: user.as_ref().map(|u| u.id).unwrap_or(0),
            color: look.and_then(|l| l.color.clone()),
            badges: look.map(|l| l.badges.clone()).unwrap_or_default(),
            badges_v2: look.map(|l| l.badges_v2.clone()).unwrap_or_default(),
            shown: look.map(|l| l.shown.clone()).unwrap_or_default(),
            name: name.into(),
            tokens: tokenize(&parts, me.as_deref()),
            plain: line::plain(&parts).into(),
            parts,
            content: text.to_string(),
            ms,
            time: line::local_time(ms, false).into(),
            time_s: line::local_time(ms, true).into(),
            reply: reply.map(|r| {
                format!(
                    "@{}: {}",
                    r.sender_username,
                    line::plain(&kciktv_core::chat::tokenize_content(&r.content))
                )
                .into()
            }),
            reply_id: reply.map(|r| r.message_id.clone()),
            reply_who: reply
                .map(|r| r.sender_username.clone())
                .unwrap_or_default()
                .into(),
            reply_tokens: tokenize(
                &reply
                    .map(|r| kciktv_core::chat::tokenize_content(&r.content))
                    .unwrap_or_default(),
                me.as_deref(),
            ),
            status: SendStatus::Sending,
            message_ref: Some(message_ref.to_string()),
            retry_reply: reply.cloned(),
            combo: 1,
            ..Default::default()
        }
    }

    fn notice(text: impl Into<SharedString>) -> ChatLine {
        let text: SharedString = text.into();
        let ms = now_ms();
        ChatLine {
            parts: vec![ContentPart::Text(text.to_string())],
            plain: text,
            ms,
            time: line::local_time(ms, false).into(),
            time_s: line::local_time(ms, true).into(),
            notice: true,
            combo: 1,
            ..Default::default()
        }
    }

    /// A styled event line.
    fn system(text: impl Into<SharedString>, icon: &'static str) -> ChatLine {
        ChatLine {
            system: Some(SystemStyle { icon }),
            ..ChatLine::notice(text)
        }
    }

    /// An event line (a sub, gifted subs, a host, a ban): a flat strip with an icon, the people it names in bold.
    fn event(text: impl Into<SharedString>, icon: &'static str, names: &[&str]) -> ChatLine {
        ChatLine {
            event_names: names
                .iter()
                .filter(|n| !n.is_empty())
                .map(|n| n.to_string())
                .collect(),
            ..ChatLine::system(text, icon)
        }
    }

    fn has_badge(&self, kind: &str) -> bool {
        self.badges.iter().any(|(k, _)| k == kind)
    }

    /// The one emote this message is made of, if that's all it is.
    fn single_emote(&self) -> Option<i64> {
        // Only that emote (once or several times), nothing else.
        if self.notice
            || self.reply.is_some()
            || self.status != SendStatus::Sent
            || self.celebration.is_some()
        {
            return None;
        }
        let mut emote = None;
        for part in &self.parts {
            match part {
                ContentPart::Text(t) if t.trim().is_empty() => {}
                ContentPart::Emote { id, .. } if emote.is_none_or(|e| e == *id) => {
                    emote = Some(*id)
                }
                _ => return None,
            }
        }
        emote
    }
}

/// Several people sending the same emote alone, one after another (Kick's emote combo).
struct Combo {
    emote: i64,
    url: SharedString,
    /// Who joined in (lowercased), first one first; each counts once.
    senders: Vec<String>,
    last: Instant,
}

/// A combo ends once no one new joins it for this long.
const COMBO_WINDOW: Duration = Duration::from_secs(6);
/// It shows from this many people.
const COMBO_SHOW: usize = 3;

impl Combo {
    fn live(&self) -> bool {
        self.last.elapsed() < COMBO_WINDOW
    }

    fn showing(&self) -> bool {
        self.live() && self.senders.len() >= COMBO_SHOW
    }
}

enum Conn {
    Connected,
    Disconnected(String),
    Reconnecting(u32, u32),
    GaveUp,
}

enum Incoming {
    Event(ChatEvent),
    /// A realtime activity (`false`) or mod-log (`true`) entry.
    Feed(bool, FeedEntry),
    Status(Conn),
}

/// Chatrooms a panel has joined, with how many panels; the chats list leaves their mentions and alerts to the panel.
static JOINED: std::sync::LazyLock<Mutex<HashMap<i64, usize>>> =
    std::sync::LazyLock::new(Default::default);

pub(crate) struct JoinGuard(i64);

impl JoinGuard {
    fn new(chatroom_id: i64) -> Self {
        *JOINED.lock().unwrap().entry(chatroom_id).or_default() += 1;
        JoinGuard(chatroom_id)
    }
}

impl Drop for JoinGuard {
    fn drop(&mut self) {
        let mut joined = JOINED.lock().unwrap();
        if let Some(n) = joined.get_mut(&self.0) {
            *n -= 1;
            if *n == 0 {
                joined.remove(&self.0);
            }
        }
    }
}

/// Whether a chat panel has `chatroom_id`'s chat open.
pub(crate) fn joined(chatroom_id: i64) -> bool {
    JOINED.lock().unwrap().contains_key(&chatroom_id)
}

/// What a reply needs of the message it answers, from the copy received here.
struct Original {
    name: SharedString,
    tokens: Arc<[Token]>,
    plain: SharedString,
    mine: bool,
}

/// What the chats list shows of a message: who, the text, when, and whether it is yours or mentions you.
pub(crate) struct Glance {
    pub name: SharedString,
    pub time: SharedString,
    pub mine: bool,
    pub mention: bool,
    /// Its text and emotes, for a preview that shows the emotes.
    pub parts: Vec<ContentPart>,
}

pub(crate) fn glance(m: &ChatMessage) -> Option<Glance> {
    if !m.is_displayable() {
        return None;
    }
    let line = ChatLine::from_message(m);
    let me = session::user();
    let mine = me.as_ref().is_some_and(|u| {
        line.sender_id == u.id
            || (!line.name.is_empty() && line.name.eq_ignore_ascii_case(&u.username))
    });
    let named = !line.mention
        && !mine
        && settings::get().chat.nick_detection
        && me.as_ref().is_some_and(|u| {
            line.parts
                .iter()
                .any(|p| matches!(p, ContentPart::Text(t) if commands::nick_in(t, &u.username)))
        });
    Some(Glance {
        name: line.name.clone(),
        time: line.time.clone(),
        mine,
        mention: (line.mention || named) && !mine,
        parts: line.parts.clone(),
    })
}

/// A mention the chats list saw in a chat no panel has open: saved to the channel's mentions, with an alert when backgrounded.
pub(crate) fn inbox_mention(slug: &str, m: &ChatMessage) {
    static LAST_TOAST: Mutex<Option<Instant>> = Mutex::new(None);
    let line = ChatLine::from_message(m);
    state::add_mention(
        slug,
        state::SavedMention {
            name: line.name.to_string(),
            color: line.color.clone(),
            text: line.plain.to_string(),
            ms: line.ms,
            id: line.id.clone(),
            slug: line.slug.clone(),
            sender_id: line.sender_id,
            content: line.content.clone(),
        },
    );
    let prefs = settings::get().chat;
    if !(prefs.mention_toast || prefs.mention_sound) || notify::app_focused() {
        return;
    }
    {
        let mut last = LAST_TOAST.lock().unwrap();
        if last.is_some_and(|t| t.elapsed() < Duration::from_secs(3)) {
            return;
        }
        *last = Some(Instant::now());
    }
    if prefs.mention_toast {
        // A click shows the Chats page's mentions.
        notify::toast_goal(
            &txf!(
                "chat_mention_toast",
                "%1$s mentioned you in %2$s's chat",
                line.name,
                slug
            ),
            &[&line.plain],
            false,
            None,
            notify::Goal::Mentions,
        );
    }
    if prefs.mention_sound {
        notify::beep();
    }
}

struct Listener(Mutex<Sender<Incoming>>);

impl Listener {
    fn send(&self, item: Incoming) {
        let _ = self.0.lock().unwrap().send(item);
    }
}

impl ChatListener for Listener {
    fn auth_token(&self) -> Option<String> {
        session::raw_token()
    }
    fn user_id(&self) -> i64 {
        session::user().map(|u| u.id).unwrap_or(0)
    }
    fn on_connected(&self) {
        self.send(Incoming::Status(Conn::Connected));
    }
    fn on_disconnected(&self, reason: String) {
        self.send(Incoming::Status(Conn::Disconnected(reason)));
    }
    fn on_reconnecting(&self, attempt: u32, max: u32) {
        self.send(Incoming::Status(Conn::Reconnecting(attempt, max)));
    }
    fn on_max_retries_reached(&self) {
        self.send(Incoming::Status(Conn::GaveUp));
    }
    fn on_subscribed(&self, _channel: String) {}
    fn on_event(&self, publication: Publication) {
        let (Some(event), Some(data)) = (publication.event, publication.data) else {
            return;
        };
        if let Some((modlog, entry)) = kciktv_core::api_chat::live_feed_entry(&event, &data) {
            self.send(Incoming::Feed(modlog, entry));
        }
        self.send(Incoming::Event(ChatEvent::parse(&event, &data)));
    }
}

/// The chat room's restrictions, one (icon, label) each: ("timer", "Slow mode (30s)").
fn chat_modes(room: &ChatroomInfo) -> Vec<(&'static str, SharedString)> {
    let mut modes = Vec::new();
    if room.slow_mode == Some(true) {
        modes.push((
            "timer",
            match room.message_interval.filter(|i| *i > 0) {
                Some(i) => txf!("chat_slow_mode_value", "Slow mode (%s)", span(i)),
                None => tx!("chat_slow_mode", "Slow mode"),
            },
        ));
    }
    if room.subscribers_mode == Some(true) {
        modes.push(("star", tx!("chat_subs_only", "Subscribers only")));
    }
    if room.followers_mode == Some(true) {
        modes.push((
            "heart",
            match room.following_min_duration.filter(|m| *m > 0) {
                Some(m) => txf!("chat_followers_value", "Followers only (%s)", span(m * 60)),
                None => tx!("chat_followers_only", "Followers only"),
            },
        ));
    }
    if room.emotes_mode == Some(true) {
        modes.push(("smile", tx!("chat_emotes_only", "Emotes only")));
    }
    modes
}

/// A short length: "30s", "5m", "2h", "1d", "1w".
fn span(secs: i64) -> SharedString {
    let s = secs.max(0);
    if s < 60 {
        txf!("chat_span_s", "%ds", s)
    } else if s < 3600 {
        txf!("chat_span_m", "%dm", s / 60)
    } else if s < 86_400 {
        txf!("chat_span_h", "%dh", s / 3600)
    } else if s < 604_800 || s % 604_800 != 0 {
        txf!("chat_span_d", "%dd", s / 86_400)
    } else {
        txf!("chat_span_w", "%dw", s / 604_800)
    }
}

/// Which channel a chat panel shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatTarget {
    pub slug: String,
    pub channel_id: Option<i64>,
    pub chatroom_id: i64,
}

/// What the chat's channel events tell the page showing the stream.
#[derive(Clone, Debug)]
pub enum ChatPanelEvent {
    /// The channel went live (`StreamerIsLive`): reload the stream.
    WentLive,
    /// The stream's title or category changed (`LivestreamUpdated`).
    StreamUpdated {
        title: Option<String>,
        category: Option<String>,
    },
    /// The moderator asked for the mod view (or back to the watch page).
    ToggleModView,
    /// The chat to a window of its own (the ⋯ menu).
    PopOut,
    /// An extension's button was clicked: `anchor` on screen (physical px), `near` the window's handle, `at` in the window.
    Extension {
        id: SharedString,
        anchor: Option<[i32; 4]>,
        near: Option<isize>,
        at: gpui::Bounds<gpui::Pixels>,
    },
}

/// Ban list rows drawn at a time.
const BANS_PAGE: usize = 50;
/// Activity feed and mod log rows drawn at a time, more on scrolling (rewrapping hundreds on width changes is slow).
const FEED_PAGE: usize = 40;

/// The list's measured heights depend on the text size and on the quick mod actions at the lines' start.
fn layout_size(font: f32, mod_quick: bool) -> u32 {
    (font * 10.) as u32 + if mod_quick { 100_000 } else { 0 }
}

/// What the mod view's widgets show of the chat's moderation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModPane {
    Activity,
    ModLog,
    StreamInfo,
    ChannelActions,
    Queue,
    Bans,
    Chatters,
}

impl gpui::EventEmitter<ChatPanelEvent> for ChatPanel {}

/// Something fetched for a sheet.
enum Load<T> {
    Idle,
    Loading,
    Ready(T),
    Failed(String),
}

impl<T> Default for Load<T> {
    fn default() -> Self {
        Load::Idle
    }
}

/// The panel sliding over the message list.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Sheet {
    User,
    Message,
    Mod,
    Bans,
    ModLog,
    Activity,
    Chatters,
    Rewards,
    Queue,
    Gifts,
    Identity,
    Mentions,
    Rules,
    CreatePoll,
    CreatePrediction,
    /// The running prediction's drawer: betting, its biggest bettors, the mods' tools.
    Prediction,
    /// Words the chat blocks.
    BannedWords,
    /// The AI moderation's levels.
    AiModeration,
    /// Sending the viewers to another channel.
    Raid,
    /// Follower, subscription and Kicks goals.
    Goals,
    /// The chat's settings: a drawer under the messages, which stay in sight.
    Settings,
    /// What the stream says (its captions) and their translations: a drawer like the settings.
    Captions,
    /// One user banned in every channel the viewer moderates.
    CrossBan,
}

impl Sheet {
    /// Drawn in the chat under the messages (still in sight), rising from the bottom, even when other sheets are docked.
    fn is_drawer(self) -> bool {
        matches!(
            self,
            Sheet::Settings
                | Sheet::Captions
                | Sheet::Rewards
                | Sheet::Gifts
                | Sheet::CreatePrediction
                | Sheet::Prediction
        )
    }

    /// The drawer's height: a share of the chat's, at most this many px (lists get more room).
    fn drawer_height(self) -> (f32, f32) {
        match self {
            Sheet::Settings | Sheet::Captions => (0.42, 320.),
            _ => (0.55, 440.),
        }
    }
}

/// Someone seen in chat (the active chatters list, @ completion).
#[derive(Clone, Debug, Default)]
struct Chatter {
    name: SharedString,
    slug: String,
    color: Option<String>,
    badges: Vec<(String, Option<i64>)>,
    last_ms: i64,
    messages: u32,
    /// Kick level (from the level badge), 0 without one.
    level: i64,
}

/// The user card's subject and what was fetched about them.
#[derive(Default)]
struct UserCard {
    name: String,
    slug: String,
    color: Option<String>,
    /// The clicked message, for Reply.
    line: Option<Arc<ChatLine>>,
    info: Load<ChannelUser>,
    messages: Load<Vec<Arc<ChatLine>>>,
    /// Their channel's banner (its `banner_image`), shown across the card's top.
    banner: Option<String>,
    /// Days in a row they claimed the daily reward (signed in only).
    streak: Option<i64>,
}

/// The signed-in user's own timeout or ban in this chat.
#[derive(Clone, Debug)]
struct MyBan {
    permanent: bool,
    until_ms: Option<i64>,
    reason: Option<String>,
}

/// Text fields of the sheets.
struct Forms {
    timeout: Entity<InputState>,
    ban_reason: Entity<InputState>,
    /// The cross-ban's own words, put before its reason.
    xban_note: Entity<InputState>,
    unban_search: Entity<InputState>,
    title: Entity<InputState>,
    category: Entity<InputState>,
    poll_title: Entity<InputState>,
    poll_options: Vec<Entity<InputState>>,
    pred_title: Entity<InputState>,
    pred_a: Entity<InputState>,
    pred_b: Entity<InputState>,
    bet: Entity<InputState>,
    reward_msg: Entity<InputState>,
    gift_msg: Entity<InputState>,
    chatter_search: Entity<InputState>,
    bans_search: Entity<InputState>,
    banned_word: Entity<InputState>,
    raid_search: Entity<InputState>,
    goal_target: Entity<InputState>,
}

/// What every line's drawing needs, read once per frame (not once per line).
#[derive(Clone, Default)]
struct View {
    size: f32,
    timestamps: bool,
    seconds: bool,
    emote_h: f32,
    animated: bool,
    badges_animated: bool,
    floating: bool,
    animation: settings::EntryAnimation,
    combos: bool,
    quick_emotes: bool,
    /// The quick bar's emotes move.
    quick_animated: bool,
    /// The emote clock's rate, frames a second.
    emote_fps: u32,
    /// The user's name without `@` counts as a mention.
    nick: bool,
    /// The strip of pinned Kicks gifts is shown.
    pinned_gifts: bool,
    /// "Mod emote channels" (their subscriber emotes, for a moderator).
    mod_channels: Vec<String>,
    /// What the list's measured heights depend on.
    layout_key: (u32, bool, bool, u32),
    hl_own: bool,
    hl_mention: bool,
    hl_mods: bool,
    hl_vips: bool,
    hl_ogs: bool,
    hl_name: bool,
    hl_fill: bool,
    me: i64,
    signed_in: bool,
    can_mod: bool,
    /// The mod view: delete / timeout / ban at the start of every line.
    mod_quick: bool,
}

/// The chat beside a stream.
pub struct ChatPanel {
    root: WeakEntity<Root>,
    target: Option<ChatTarget>,
    /// The channel id (given, or read from the channel once loaded).
    channel_id: Option<i64>,
    client: Option<ChatClient>,
    /// Counts this panel's chatroom as joined (see [`joined`]) while it is.
    joined: Option<JoinGuard>,
    /// Bumped per channel, so late answers for the previous one are dropped.
    generation: u64,
    /// The session the standing (mod, points…) was loaded for.
    session_epoch: u64,
    /// The i18n generation the inputs' placeholders were set for.
    lang_generation: u64,
    view: View,
    /// Drawn as a messenger's conversation (bubbles, own messages at the right): the Chats page.
    bubbles: bool,
    /// The cross-ban sheet's choices and outcomes.
    xban: xban::XBan,
    /// The window is wide enough for the user card beside the conversation (bubbles mode) instead of over it.
    side_room: bool,
    /// The user card's message history: oldest at the top, drawn only where it shows (any length).
    pub(super) card_list: ListState,
    /// Ctrl+F: searching the chat's lines by sender or text.
    find: find::Find,
    /// The emotes are open over the message box (in the flow: the messages move up).
    emotes_open: bool,
    /// The emote picker's Unicode emoji tab.
    emoji: Entity<crate::chat::emoji_picker::EmojiPicker>,
    /// The panel takes the keyboard when clicked (Ctrl+F finds in this chat).
    focus: gpui::FocusHandle,
    /// The settings generation and session epoch `view` was read at.
    view_read: (u64, u64),
    lines: VecDeque<Arc<ChatLine>>,
    list: ListState,
    /// Lines the list knows about; it hears about the rest once per batch (`sync_list`).
    list_known: usize,
    /// Lines dropped from the front since the list last heard.
    list_trim: usize,
    /// The first line changed in place since the list last heard.
    list_dirty: Option<usize>,
    /// Lines that arrived this second, and in the last whole second.
    rate_count: u32,
    lines_per_s: u32,
    /// New lines that weren't drawn yet (drawing is held back while they can't be seen).
    deferred: bool,
    last_draw: Instant,
    /// The emote clock: when it started, its time at this draw, and whether this draw showed anything that moves.
    anim_start: Instant,
    anim_ms: u64,
    moving: std::cell::Cell<bool>,
    /// This change is only the emote clock's next frame: views drawn from the chat outside the panel skip it.
    anim_only: std::cell::Cell<bool>,
    /// An animation frame is asked for (see [`request_anim_frame`]).
    anim_pending: std::rc::Rc<std::cell::Cell<bool>>,
    /// A line drawn this frame is still coming in (its animation wants the next frame).
    entering: std::cell::Cell<bool>,
    /// This change is only new chat lines: mod view widgets that don't show them skip it.
    msg_only: std::cell::Cell<bool>,
    /// The emote picker's scroll (only the emotes in sight there move).
    emote_scroll: gpui::ScrollHandle,
    seq: u64,
    history_loading: bool,
    /// Older history: loading now, the next page's cursor, whether there's more, and lines added beyond `KEEP`.
    older_loading: bool,
    history_cursor: Option<String>,
    history_more: bool,
    older_extra: usize,
    /// A line just jumped to (a reply's original), lit up for a moment.
    jump_highlight: Option<(String, Instant)>,
    /// The lines a moderator cleared, until restored or dismissed.
    cleared: Vec<Arc<ChatLine>>,
    /// Who pinned the message and when (ms), whether it shows whole, and whether unpinning asks.
    pinned_by: Option<String>,
    pinned_at: Option<i64>,
    pinned_expanded: bool,
    unpin_confirm: bool,
    /// Recent chat-mode notices (mode, on, when, line seq): a mode event naming its moderator rewrites the room update's line.
    mode_notices: Vec<(ChatMode, bool, Instant, u64)>,
    /// Scrolled up: new lines don't move the view.
    paused: bool,
    /// New messages waiting for their emotes (oldest first, with arrival), so they show with the pictures, not names.
    held: VecDeque<(ChatLine, Instant)>,
    unseen: usize,
    status: Option<SharedString>,
    gave_up: bool,
    connected_once: bool,
    disconnected_at: Option<i64>,
    /// Reconnected after a gap starting then (ms): offer to load what was missed.
    missed_since: Option<i64>,
    loading_missed: bool,
    room: ChatroomInfo,
    pinned: Option<Arc<ChatLine>>,
    /// The live strip (pinned message, poll, prediction): which one shows, and whether it's hidden to header buttons.
    live_tab: live_strip::LiveTab,
    live_collapsed: bool,
    /// The captions drawer.
    transcript: transcript::Transcript,
    /// Subscriber badge per month threshold, ascending.
    sub_badges: Vec<(i64, SharedString)>,
    input: Entity<InputState>,
    forms: Forms,
    /// Values to put into inputs at the next draw (it needs the window).
    pending_inputs: Vec<(Entity<InputState>, String)>,
    reply: Option<ReplyTarget>,
    sending: bool,
    send_error: Option<SharedString>,
    last_sent: Option<Instant>,
    emotes: Vec<EmoteCategory>,
    /// Subscriber emotes of the channels in "mod emote channels", for a moderator here.
    mod_emotes: Vec<EmoteCategory>,
    /// The channel and list `mod_emotes` were loaded for.
    mod_emotes_for: Option<(String, Vec<String>)>,
    /// The follow-age countdown last drawn (minutes), to redraw when it moves.
    follow_wait_shown: Option<i64>,
    /// The quick emote bar's emotes, with what they were worked out from.
    quick_cache: Option<(
        (usize, u64, usize, usize, bool, u64),
        Vec<composer::PickEmote>,
    )>,
    emote_tab: usize,
    /// The suggestions menu: the row the keys are on, its scroll, and the text it was closed (Esc) for.
    suggest_ix: usize,
    suggest_scroll: gpui::ScrollHandle,
    suggest_closed: Option<String>,
    /// What was sent (oldest first, for Up), the one shown while stepping, and the draft typed before.
    sent: Vec<String>,
    sent_at: Option<usize>,
    sent_draft: String,
    /// Settings the list was measured with.
    layout_key: (u32, bool, bool, u32),
    // ---- standing ----
    me: Option<ChannelMe>,
    /// A milestone waiting to be shared, whether its banner shows, and whether the next message shares it.
    celebration: Option<kciktv_core::api_chat::Celebration>,
    celebration_banner: bool,
    celebrating: bool,
    celebration_seq: usize,
    /// Kick clips linked in chat, by id.
    clips: std::collections::HashMap<String, clips::ClipCard>,
    /// Emotes floating up over the chat.
    floating: Entity<floating::FloatingLayer>,
    /// The emote combo going on (shown as a pill over the bottom of the chat).
    combo: Option<Combo>,
    my_ban: Option<MyBan>,
    rules: Option<String>,
    rules_agreed: bool,
    // ---- live cards ----
    poll: Option<(Poll, Instant)>,
    prediction: Option<Prediction>,
    prediction_vote: Option<PredictionVote>,
    prediction_done_at: Option<Instant>,
    poll_duration: i64,
    poll_display: i64,
    prediction_duration: i64,
    // ---- points and Kicks ----
    points: Option<i64>,
    points_pop: Option<(i64, Instant, u64)>,
    kicks: Option<i64>,
    pinned_gifts: Vec<GiftEvent>,
    /// The top gifters (subs, KICKs) over the chat.
    leaderboard: leaderboard::Board,
    // ---- sheets ----
    sheet: Option<Sheet>,
    /// Sheets open outside the panel (the watch page's dock), leaving the whole chat in sight.
    docked: bool,
    /// Bumped whenever a sheet opens (its open animation plays again).
    sheet_seq: u64,
    /// A just-closed drawer sinking back for a moment, with the `sheet_seq` it closed at (a later close isn't cut short).
    closing_drawer: Option<(Sheet, u64)>,
    /// Shown in the mod view (quick mod actions on the lines).
    mod_view: bool,
    /// The watch page lets the chat go to a window of its own (the ⋯ menu's entry).
    can_pop_out: bool,
    /// A line's quick ban, clicked once: a second click within a few seconds bans.
    ban_armed: Option<(u64, Instant)>,
    /// How many of the ban list are drawn (more on demand; a long list drawn whole is slow).
    bans_limit: usize,
    /// The unban requests' window.
    unban: unban::Unban,
    /// How many of the activity feed and the mod log are drawn (see [`FEED_PAGE`]).
    feed_limit: [usize; 2],
    user_card: UserCard,
    action_line: Option<Arc<ChatLine>>,
    bans: Load<Vec<BanItem>>,
    modlog: Load<Vec<FeedEntry>>,
    activity: Load<Vec<FeedEntry>>,
    rewards: Load<Vec<Reward>>,
    reward_pick: Option<Reward>,
    queue: Load<Vec<Redemption>>,
    manage_rewards: Load<Vec<Reward>>,
    queue_selected: HashSet<String>,
    gifts: Load<Vec<Gift>>,
    gift_pick: Option<Gift>,
    /// The Kicks slider is being dragged.
    gift_drag: bool,
    /// The heap of coins over the Kicks slider for big gifts (its own view: drawn again each frame).
    kicks_pile: Option<Entity<kicks_pile::KicksPile>>,
    identity: Load<ChatIdentity>,
    identity_badges: Vec<String>,
    identity_v2: Vec<String>,
    identity_color: Option<String>,
    /// How your own messages look here (name colour, badges), for one sent before any of yours is in the chat.
    own_look: Option<Arc<ChatLine>>,
    stream_mature: Option<bool>,
    stream_category: Option<(i64, String)>,
    /// The category's picture, the stream's language and title (as saved: the editor's fields change apart).
    stream_category_img: Option<String>,
    stream_language: Option<String>,
    stream_title: String,
    /// (id, name, picture).
    category_hits: Vec<(i64, String, Option<String>)>,
    /// The most watched categories: the editor's list before anything is searched.
    category_top: Vec<(i64, String, Option<String>)>,
    /// The stream editor's category window is open (search and the most watched ones, over the editor).
    category_picking: bool,
    category_search: u64,
    chatters: HashMap<String, Chatter>,
    chatter_filter: &'static str,
    unread_mentions: usize,
    last_toast: Option<Instant>,
    flash: Option<(SharedString, bool, Instant)>,
    busy: bool,
    /// The line under the mouse (its action toolbar is drawn).
    hovered: Option<u64>,
    /// The moderation, user card and chat sheets' own state.
    extras: extras::Extras,
    /// The extensions' buttons (set by the watch page), and the panel of one open under its button.
    ext_buttons: Vec<crate::system::ext::ChatButton>,
    ext_open: Option<(SharedString, gpui::AnyView, gpui::Bounds<gpui::Pixels>)>,
    /// The open panel asking to close (its own X).
    _ext_dismiss: Option<gpui::Subscription>,
    _subs: Vec<Subscription>,
}

impl ChatPanel {
    pub fn new(root: WeakEntity<Root>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx));
        let mut subs =
            vec![
                cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
                    match event {
                        InputEvent::PressEnter { .. } => this.send(window, cx),
                        InputEvent::Change => {
                            this.suggest_ix = 0;
                            cx.notify()
                        }
                        _ => {}
                    }
                }),
            ];
        let emoji =
            cx.new(|cx| crate::chat::emoji_picker::EmojiPicker::new(composer::EMOJI_GRID_H, window, cx));
        // A picked emoji goes in at the caret as text; the picker stays open.
        subs.push(cx.subscribe_in(
            &emoji,
            window,
            |this, _, e: &crate::chat::emoji_picker::Picked, window, cx| {
                this.insert_text(&e.0, window, cx)
            },
        ));
        let mut field = || cx.new(|cx| InputState::new(window, cx));
        let forms = Forms {
            timeout: field(),
            ban_reason: field(),
            xban_note: field(),
            unban_search: field(),
            title: field(),
            category: field(),
            poll_title: field(),
            poll_options: (0..6).map(|_| field()).collect(),
            pred_title: field(),
            pred_a: field(),
            pred_b: field(),
            bet: field(),
            reward_msg: field(),
            gift_msg: field(),
            chatter_search: field(),
            bans_search: field(),
            banned_word: field(),
            raid_search: field(),
            goal_target: field(),
        };
        subs.push(cx.subscribe_in(
            &forms.raid_search,
            window,
            |this, _, event: &InputEvent, _, cx| {
                if let InputEvent::Change = event {
                    this.search_raid(cx);
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &forms.unban_search,
            window,
            |this, _, event: &InputEvent, _, cx| {
                if let InputEvent::Change = event {
                    this.unban_search_changed(cx);
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &forms.banned_word,
            window,
            |this, _, event: &InputEvent, _, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.add_banned_word(cx);
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &forms.category,
            window,
            |this, _, event: &InputEvent, _, cx| {
                if let InputEvent::Change = event {
                    this.search_categories(cx);
                }
            },
        ));
        for f in [&forms.chatter_search, &forms.gift_msg, &forms.bans_search, &forms.xban_note] {
            subs.push(
                cx.subscribe_in(f, window, |_, _, event: &InputEvent, _, cx| {
                    if let InputEvent::Change = event {
                        cx.notify();
                    }
                }),
            );
        }
        // The emote clock: one redraw per tick while something on screen moves. Not drawn for a while (nothing
        // moves, or its window is minimized or in the tray), it only looks in now and then.
        cx.spawn(async move |this, cx| {
            loop {
                let Ok((busy, fps, drawn)) = this.update(cx, |panel, _| {
                    (panel.lines_per_s > BUSY_LINES_PER_S, panel.view.emote_fps, panel.last_draw)
                }) else {
                    return;
                };
                let tick = frames::tick(fps, busy);
                let wait = if drawn.elapsed() > EMOTE_CLOCK_IDLE_AFTER {
                    EMOTE_CLOCK_IDLE.max(tick)
                } else {
                    tick
                };
                cx.background_executor().timer(wait).await;
                let alive = this.update(cx, |panel, cx| {
                    // A draw for new lines just moved them too.
                    if panel.moving.get() && panel.last_draw.elapsed() >= tick / 2 {
                        panel.moving.set(false);
                        panel.anim_only.set(true);
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    return;
                }
                // The observers ran as that update ended: the next change is a real one again.
                let _ = this.update(cx, |panel, _| panel.anim_only.set(false));
            }
        })
        .detach();
        let list = ListState::new(0, ListAlignment::Bottom, px(400.));
        // The new lines' glide moves at the display's rate, as an animation's frames (what is drawn from the
        // chat outside the panel skips them).
        let anim_pending = std::rc::Rc::new(std::cell::Cell::new(false));
        {
            let me = cx.entity().downgrade();
            let pending = anim_pending.clone();
            list.set_glide_frame(move |window, _| request_anim_frame(&me, &pending, window));
        }
        let me = cx.entity().downgrade();
        list.set_scroll_handler(move |event, _, cx| {
            let paused = event.is_scrolled;
            let at_top = event.visible_range.start == 0;
            let later = me.clone();
            let _ = me.update(cx, |panel, cx| {
                if panel.paused != paused {
                    panel.paused = paused;
                    if !paused {
                        panel.unseen = 0;
                        panel.older_extra = 0;
                    }
                    cx.notify();
                }
                // Scrolled up to the oldest line: load the page before it. Deferred: the list is borrowed while it reports
                // a scroll, and loading changes it.
                if paused && at_top && !panel.older_loading && panel.history_more {
                    cx.defer(move |cx| drop(later.update(cx, |panel, cx| panel.load_older(cx))));
                }
            });
        });
        // Ctrl+F: the search in this chat (the one holding the keyboard, else the one last drawn in the
        // window when nothing does); Escape closes it.
        let find = find::Find::new(window, cx);
        let focus = cx.focus_handle();
        subs.push(
            cx.subscribe_in(&find.input, window, |this, _, event: &InputEvent, _, cx| {
                if let InputEvent::Change = event {
                    this.find_changed(cx);
                }
            }),
        );
        {
            let me = cx.entity().downgrade();
            let window_id = window.window_handle().window_id();
            subs.push(cx.intercept_keystrokes(move |event, window, cx| {
                if window.window_handle().window_id() != window_id {
                    return;
                }
                let k = &event.keystroke;
                let m = &k.modifiers;
                let find = k.key == "f" && (m.control || m.platform) && !m.alt && !m.shift;
                let escape = k.key == "escape" && !m.modified();
                if !find && !escape {
                    return;
                }
                let handled = me
                    .update(cx, |panel, cx| {
                        let ours = panel.focus.contains_focused(window, cx)
                            || (window.focused(cx).is_none()
                                && LAST_DRAWN.with_borrow(|l| l.get(&window_id).copied())
                                    == Some(cx.entity_id()));
                        if !ours || panel.target.is_none() {
                            return false;
                        }
                        if find {
                            panel.open_find(window, cx);
                            true
                        } else if panel.find.open {
                            panel.close_find(window, cx);
                            true
                        } else if panel.emotes_open {
                            panel.emotes_open = false;
                            cx.notify();
                            true
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false);
                if handled {
                    cx.stop_propagation();
                }
            }));
        }
        // The user card's history: scrolled near its oldest line, the page before it comes.
        let card_list = ListState::new(0, ListAlignment::Bottom, px(300.));
        let me = cx.entity().downgrade();
        card_list.set_scroll_handler(move |event, _, cx| {
            let near_top = event.visible_range.start <= 8;
            let scrolled = event.is_scrolled;
            let later = me.clone();
            let _ = me.update(cx, |panel, cx| {
                // Scrolled up from the newest line: older pages keep the view where it is.
                panel.extras.history.scrolled = scrolled;
                if !near_top {
                    return;
                }
                let h = &panel.extras.history;
                if h.api && !h.busy && h.cursor.is_some() {
                    // After this event: the list is borrowed while it reports a scroll.
                    cx.defer(move |cx| {
                        drop(later.update(cx, |panel, cx| panel.load_user_history(false, cx)))
                    });
                }
            });
        });
        ChatPanel {
            root,
            target: None,
            channel_id: None,
            client: None,
            joined: None,
            generation: 0,
            session_epoch: session::epoch(),
            lang_generation: u64::MAX,
            view: View::default(),
            view_read: (0, u64::MAX),
            list_known: 0,
            list_trim: 0,
            list_dirty: None,
            rate_count: 0,
            lines_per_s: 0,
            deferred: false,
            last_draw: Instant::now(),
            anim_start: Instant::now(),
            anim_ms: 0,
            moving: Default::default(),
            anim_only: Default::default(),
            anim_pending,
            entering: Default::default(),
            msg_only: Default::default(),
            emote_scroll: gpui::ScrollHandle::new(),
            lines: VecDeque::new(),
            list,
            seq: 0,
            history_loading: false,
            older_loading: false,
            history_cursor: None,
            history_more: true,
            older_extra: 0,
            jump_highlight: None,
            cleared: Vec::new(),
            pinned_by: None,
            pinned_at: None,
            pinned_expanded: false,
            unpin_confirm: false,
            mode_notices: Vec::new(),
            paused: false,
            held: VecDeque::new(),
            unseen: 0,
            status: None,
            gave_up: false,
            connected_once: false,
            disconnected_at: None,
            missed_since: None,
            loading_missed: false,
            room: ChatroomInfo::default(),
            pinned: None,
            live_tab: live_strip::LiveTab::Pinned,
            live_collapsed: false,
            transcript: Default::default(),
            sub_badges: Vec::new(),
            input,
            forms,
            pending_inputs: Vec::new(),
            reply: None,
            sending: false,
            send_error: None,
            last_sent: None,
            emotes: Vec::new(),
            mod_emotes: Vec::new(),
            mod_emotes_for: None,
            follow_wait_shown: None,
            quick_cache: None,
            emote_tab: 0,
            suggest_ix: 0,
            suggest_scroll: gpui::ScrollHandle::new(),
            suggest_closed: None,
            sent: Vec::new(),
            sent_at: None,
            sent_draft: String::new(),
            layout_key: (0, false, false, 0),
            me: None,
            celebration: None,
            celebration_banner: false,
            celebrating: false,
            celebration_seq: 0,
            clips: Default::default(),
            floating: cx.new(|_| floating::FloatingLayer::new()),
            combo: None,
            my_ban: None,
            rules: None,
            rules_agreed: true,
            poll: None,
            prediction: None,
            prediction_vote: None,
            prediction_done_at: None,
            poll_duration: 120,
            poll_display: 30,
            prediction_duration: 120,
            points: None,
            points_pop: None,
            kicks: None,
            pinned_gifts: Vec::new(),
            leaderboard: Default::default(),
            sheet: None,
            docked: false,
            sheet_seq: 0,
            closing_drawer: None,
            mod_view: false,
            can_pop_out: false,
            ban_armed: None,
            bans_limit: BANS_PAGE,
            unban: Default::default(),
            feed_limit: [FEED_PAGE; 2],
            hovered: None,
            bubbles: false,
            xban: Default::default(),
            side_room: false,
            card_list,
            find,
            focus,
            emotes_open: false,
            emoji,
            user_card: UserCard::default(),
            action_line: None,
            bans: Load::Idle,
            modlog: Load::Idle,
            activity: Load::Idle,
            rewards: Load::Idle,
            reward_pick: None,
            queue: Load::Idle,
            manage_rewards: Load::Idle,
            queue_selected: HashSet::new(),
            gifts: Load::Idle,
            gift_pick: None,
            gift_drag: false,
            kicks_pile: None,
            identity: Load::Idle,
            identity_badges: Vec::new(),
            identity_v2: Vec::new(),
            identity_color: None,
            own_look: None,
            stream_mature: None,
            stream_category: None,
            stream_category_img: None,
            stream_language: None,
            stream_title: String::new(),
            category_hits: Vec::new(),
            category_top: Vec::new(),
            category_picking: false,
            category_search: 0,
            chatters: HashMap::new(),
            chatter_filter: "all",
            unread_mentions: 0,
            last_toast: None,
            flash: None,
            busy: false,
            extras: Default::default(),
            ext_buttons: Vec::new(),
            ext_open: None,
            _ext_dismiss: None,
            _subs: subs,
        }
    }

    /// Tells the list about lines added, dropped and changed since it last heard (once per batch, not per message).
    fn sync_list(&mut self) {
        let len = self.lines.len();
        if self.list_trim > 0 && self.list_trim >= self.list_known {
            self.list.reset(len);
        } else {
            if self.list_trim > 0 {
                self.list.splice(0..self.list_trim, 0);
                self.list_known -= self.list_trim;
                // A bubble's look depends on the line above it: the new first one starts a group.
                if self.bubbles && self.list_known > 0 {
                    self.list.splice(0..1, 1);
                }
            }
            if let Some(ix) = self.list_dirty.filter(|ix| *ix < self.list_known) {
                self.list.splice(ix..self.list_known, self.list_known - ix);
            }
            if len > self.list_known {
                self.list
                    .splice(self.list_known..self.list_known, len - self.list_known);
            } else if len < self.list_known {
                self.list.reset(len);
            }
        }
        self.list_known = len;
        self.list_trim = 0;
        self.list_dirty = None;
        self.refresh_find();
    }

    /// Draws the lines as a messenger's bubbles (the Chats page) or as Kick's chat.
    pub fn set_bubbles(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.bubbles != on {
            self.bubbles = on;
            self.reset_list();
            cx.notify();
        }
    }

    /// Starts the list over from the lines (measuring them again, at the bottom).
    fn reset_list(&mut self) {
        self.list.reset(self.lines.len());
        self.list_known = self.lines.len();
        self.list_trim = 0;
        self.list_dirty = None;
    }

    /// Whether a new line animates in: not while scrolled up or covered, nor when lines pour in (constant redraws).
    pub(super) fn animate_entries(&self) -> bool {
        self.view.animation != settings::EntryAnimation::None
            && !self.paused
            && !self.sheet_covers()
            && self.lines_per_s <= BUSY_LINES_PER_S
    }

    /// The inputs' placeholders, in the UI language.
    fn set_placeholders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let f = &self.forms;
        let mut pairs: Vec<(Entity<InputState>, SharedString)> = vec![
            (
                self.input.clone(),
                tx!("chat_placeholder", "Send a message"),
            ),
            (
                self.find.input.clone(),
                tx!("chat_find_placeholder", "Search messages or users"),
            ),
            (f.timeout.clone(), tx!("chat_minutes", "Minutes")),
            (
                f.ban_reason.clone(),
                tx!("chat_ban_reason", "Reason (optional)"),
            ),
            (
                f.xban_note.clone(),
                tx!("xban_note_hint", "Goes first (optional)"),
            ),
            (
                f.unban_search.clone(),
                tx!("unban_search", "Search appeals by username"),
            ),
            (f.title.clone(), tx!("chat_stream_title", "Stream title")),
            (
                f.category.clone(),
                tx!("chat_search_categories", "Search categories"),
            ),
            (f.poll_title.clone(), tx!("chat_poll_question", "Question")),
            (
                f.pred_title.clone(),
                tx!("chat_prediction_question", "What will happen?"),
            ),
            (f.pred_a.clone(), txf!("chat_outcome_n", "Outcome %d", 1)),
            (f.pred_b.clone(), txf!("chat_outcome_n", "Outcome %d", 2)),
            (f.bet.clone(), tx!("chat_points", "Points")),
            (
                f.reward_msg.clone(),
                tx!("chat_your_message", "Your message"),
            ),
            (
                f.gift_msg.clone(),
                tx!("chat_message_optional", "Message (optional)"),
            ),
            (
                f.chatter_search.clone(),
                tx!("chat_search_chatters", "Search chatters"),
            ),
            (
                f.bans_search.clone(),
                tx!("chat_search_bans", "Search banned users"),
            ),
        ];
        for (i, o) in f.poll_options.iter().enumerate() {
            pairs.push((o.clone(), txf!("chat_option_n", "Option %d", i + 1)));
        }
        for (input, text) in pairs {
            input.update(cx, |i, cx| i.set_placeholder(text, window, cx));
        }
    }

    /// Joins `target`'s chat (leaving the previous one); the same target again does nothing.
    pub fn set_channel(&mut self, target: ChatTarget, cx: &mut Context<Self>) {
        if self.target.as_ref() == Some(&target) {
            return;
        }
        self.disconnect();
        self.generation += 1;
        self.lines.clear();
        self.held.clear();
        self.reset_list();
        self.paused = false;
        self.unseen = 0;
        self.room = ChatroomInfo::default();
        self.pinned = None;
        self.live_tab = live_strip::LiveTab::Pinned;
        self.live_collapsed = false;
        self.sub_badges.clear();
        self.reply = None;
        self.send_error = None;
        self.emotes.clear();
        self.mod_emotes.clear();
        self.mod_emotes_for = None;
        self.emote_tab = 0;
        self.status = Some(tx!("chat_connecting", "Connecting to chat…"));
        self.gave_up = false;
        self.connected_once = false;
        self.disconnected_at = None;
        self.missed_since = None;
        self.channel_id = target.channel_id;
        self.history_loading = true;
        self.older_loading = false;
        self.history_cursor = None;
        self.history_more = true;
        self.older_extra = 0;
        self.jump_highlight = None;
        self.cleared.clear();
        self.pinned_by = None;
        self.pinned_at = None;
        self.pinned_expanded = false;
        self.unpin_confirm = false;
        self.mode_notices.clear();
        self.reset_channel_state();

        let (tx, rx) = channel();
        let client = ChatClient::new(rt::handle(), rt::http(), Arc::new(Listener(Mutex::new(tx))));
        client.connect();
        client.subscribe_to_chat(target.chatroom_id);
        if let Some(user) = session::user() {
            client.subscribe_to_channel_points(user.id);
        }
        if let Some(id) = target.channel_id {
            client.subscribe_to_channel_events(id);
            client.subscribe_to_predictions(id);
        }
        self.client = Some(client);
        self.joined = Some(JoinGuard::new(target.chatroom_id));
        self.drain(rx, cx);
        // Asked once the rules are in (and again when they change).
        self.rules_agreed = true;
        self.target = Some(target.clone());
        self.load_extras(&target, cx);
        cx.notify();
    }

    /// Forgets everything that belongs to the previous channel or account.
    fn reset_channel_state(&mut self) {
        self.me = None;
        self.set_celebration(None);
        self.clips.clear();
        self.my_ban = None;
        self.rules = None;
        self.rules_agreed = true;
        self.poll = None;
        self.prediction = None;
        self.prediction_vote = None;
        self.prediction_done_at = None;
        self.points = None;
        self.points_pop = None;
        self.kicks = None;
        self.pinned_gifts.clear();
        self.leaderboard.reset();
        self.sheet = None;
        self.user_card = UserCard::default();
        self.action_line = None;
        self.bans = Load::Idle;
        self.modlog = Load::Idle;
        self.activity = Load::Idle;
        self.rewards = Load::Idle;
        self.reward_pick = None;
        self.queue = Load::Idle;
        self.manage_rewards = Load::Idle;
        self.queue_selected.clear();
        self.gift_pick = None;
        self.identity = Load::Idle;
        self.stream_mature = None;
        self.stream_category = None;
        self.stream_category_img = None;
        self.stream_language = None;
        self.stream_title.clear();
        self.category_hits.clear();
        self.category_picking = false;
        self.chatters.clear();
        self.extras = Default::default();
        self.unread_mentions = 0;
        self.flash = None;
        self.last_sent = None;
    }

    #[allow(dead_code)]
    pub fn stop(&mut self) {
        self.disconnect();
        self.target = None;
    }

    fn disconnect(&mut self) {
        if let Some(client) = self.client.take() {
            client.disconnect();
        }
        self.joined = None;
    }

    fn slug(&self) -> Option<String> {
        self.target.as_ref().map(|t| t.slug.clone())
    }

    /// The chat has its channel (what the mod view's widgets load from).
    pub fn has_channel(&self) -> bool {
        self.target.is_some()
    }

    /// The viewer's standing in the channel has come (`can_moderate` is an answer, not a guess).
    pub(crate) fn me_known(&self) -> bool {
        self.me.is_some()
    }

    pub(crate) fn can_moderate(&self) -> bool {
        self.me.as_ref().is_some_and(|m| m.can_moderate())
    }

    /// Runs `work` on the runtime and hands its result to `done` (dropped if the channel changed).
    fn act<T: Send + 'static>(
        &mut self,
        work: impl Future<Output = kciktv_core::Result<T>> + Send + 'static,
        done: impl FnOnce(&mut ChatPanel, Result<T, String>, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let generation = self.generation;
        let fetch = rt::spawn(work);
        cx.spawn(async move |this, cx| {
            let result = match fetch.await {
                Some(Ok(v)) => Ok(v),
                Some(Err(e)) => Err(e.to_string()),
                None => Err(t("chat_err_cancelled").to_string()),
            };
            let _ = this.update(cx, |panel, cx| {
                if panel.generation == generation {
                    done(panel, result, cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// A one-shot action whose outcome is only reported (`ok` on success).
    fn call(
        &mut self,
        ok: SharedString,
        work: impl Future<Output = kciktv_core::Result<()>> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        self.act(
            work,
            move |panel, result, _| match result {
                Ok(()) => {
                    if !ok.is_empty() {
                        panel.flash(ok, false)
                    }
                }
                Err(e) => panel.flash(e, true),
            },
            cx,
        );
    }

    fn flash(&mut self, text: impl Into<SharedString>, error: bool) {
        self.flash = Some((text.into(), error, Instant::now()));
    }

    fn set_input(&mut self, input: &Entity<InputState>, value: impl Into<String>) {
        self.pending_inputs.push((input.clone(), value.into()));
    }

    /// The room's live modes over the channel detail's, which can be stale (e.g. miss subscribers-only until a send fails).
    fn refresh_chat_settings(&mut self, channel_id: i64, cx: &mut Context<Self>) {
        let generation = self.generation;
        let fetch = rt::spawn(async move { rt::api().chat_settings(channel_id).await });
        cx.spawn(async move |this, cx| {
            let Some(Ok(settings)) = fetch.await else {
                return;
            };
            let _ = this.update(cx, |panel, cx| {
                if panel.generation != generation {
                    return;
                }
                let age = settings
                    .minimum_account_age
                    .as_ref()
                    .map(|a| (a.enabled, a.duration_seconds.unwrap_or(0)));
                let age_changed = age.is_some() && age != panel.extras.account_age;
                if age_changed {
                    panel.extras.account_age = age;
                }
                if settings.apply_to(&mut panel.room) || age_changed {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// [`Self::refresh_chat_settings`] for the channel shown.
    fn refresh_chat_settings_now(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.channel_id {
            self.refresh_chat_settings(id, cx);
        }
    }

    /// Recent history, chat modes, pinned message, badges and emotes, and (signed in) the user's standing and the rest.
    fn load_extras(&mut self, target: &ChatTarget, cx: &mut Context<Self>) {
        let generation = self.generation;
        if let Some(channel_id) = target.channel_id {
            self.load_history(channel_id, cx);
        }
        let slug = target.slug.clone();
        let fetch = rt::spawn(async move {
            let api = rt::api();
            let (channel, emotes) = tokio::join!(api.channel(&slug), api.emotes(&slug));
            (channel, emotes)
        });
        let own_slug = target.slug.clone();
        let had_id = target.channel_id.is_some();
        cx.spawn(async move |this, cx| {
            let Some((channel, emotes)) = fetch.await else {
                return;
            };
            let _ = this.update(cx, |panel, cx| {
                if panel.generation != generation {
                    return;
                }
                match channel {
                    Ok(channel) => {
                        crate::chat::goals::set_sub_badge(channel.id, channel.subscriber_badge_for(1));
                        panel.sub_badges = channel
                            .subscriber_badge_urls()
                            .into_iter()
                            .map(|(m, u)| (m, u.into()))
                            .collect();
                        if let Some(room) = channel.chatroom.clone() {
                            if panel.pinned.is_none() {
                                let pin = room
                                    .pinned_message
                                    .as_ref()
                                    .filter(|m| m.is_displayable())
                                    .map(|m| Arc::new(ChatLine::from_message(m)));
                                let at = pin.as_ref().map(|p| p.ms);
                                panel.set_pinned(pin, None, at);
                            }
                            panel.room = room;
                        }
                        if channel.id > 0 {
                            panel.refresh_chat_settings(channel.id, cx);
                        }
                        if !had_id && channel.id > 0 {
                            panel.channel_id = Some(channel.id);
                            if let Some(client) = &panel.client {
                                client.subscribe_to_channel_events(channel.id);
                                client.subscribe_to_predictions(channel.id);
                            }
                            panel.load_history(channel.id, cx);
                        }
                    }
                    Err(e) => {
                        log::warn!("chat channel info: {e}");
                        if !had_id {
                            panel.history_loading = false;
                        }
                    }
                }
                match emotes {
                    Ok(mut list) => {
                        list.retain(|c| !c.emotes.is_empty());
                        // This channel's own emotes first.
                        list.sort_by_key(|c| {
                            !(c.is_channel_emotes() && c.slug.as_deref() == Some(own_slug.as_str()))
                        });
                        panel.emotes = list;
                    }
                    Err(e) => log::warn!("emotes: {e}"),
                }
                panel.load_standing(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn load_history(&mut self, channel_id: i64, cx: &mut Context<Self>) {
        self.history_loading = true;
        self.act(
            async move { rt::api().chat_history(channel_id, None).await },
            |panel, result, _| {
                panel.history_loading = false;
                match result {
                    Ok(history) => {
                        panel.history_cursor = history.cursor().map(str::to_string);
                        panel.history_more = true;
                        let known: HashSet<String> =
                            panel.lines.iter().map(|l| l.id.clone()).collect();
                        let mut older: Vec<ChatLine> = history
                            .messages()
                            .iter()
                            .filter(|m| !known.contains(&m.id))
                            .map(ChatLine::from_message)
                            .collect();
                        panel.settle_replies(&mut older);
                        for mut line in older.into_iter().rev() {
                            panel.seq += 1;
                            line.seq = panel.seq;
                            panel.track(&line);
                            panel.lines.push_front(Arc::new(line));
                        }
                        while panel.lines.len() > KEEP {
                            panel.lines.pop_front();
                        }
                        panel.reset_list();
                        panel.paused = false;
                        if panel.pinned.is_none() {
                            if let Some(p) = history.pinned_message() {
                                let pin = p
                                    .message
                                    .as_ref()
                                    .filter(|m| m.is_displayable())
                                    .map(|m| Arc::new(ChatLine::from_message(m)));
                                let by = p.pinned_by.as_ref().and_then(|s| s.username.clone());
                                let at = pin.as_ref().map(|l| l.ms);
                                panel.set_pinned(pin, by, at);
                            }
                        }
                    }
                    Err(e) => log::warn!("chat history: {e}"),
                }
            },
            cx,
        );
    }

    /// Loads the history page before the oldest line (Kick's cursor, else the oldest time in µs) above a loading row.
    fn load_older(&mut self, cx: &mut Context<Self>) {
        if self.older_loading || self.history_loading || !self.history_more || self.sheet_covers() {
            return;
        }
        let Some(channel_id) = self.channel_id else {
            return;
        };
        let Some(oldest) = self
            .lines
            .iter()
            .find(|l| !l.notice && !l.loader && !l.id.is_empty() && l.status == SendStatus::Sent)
        else {
            return;
        };
        let cursor = self
            .history_cursor
            .clone()
            .unwrap_or_else(|| (oldest.ms * 1000).to_string());
        self.older_loading = true;
        // The loading row, in sight at the top.
        self.sync_list();
        self.seq += 1;
        self.lines.push_front(Arc::new(ChatLine {
            seq: self.seq,
            loader: true,
            notice: true,
            combo: 1,
            ..Default::default()
        }));
        self.list.splice(0..0, 1);
        self.list_known += 1;
        self.older_extra += 1;
        self.list.scroll_to(gpui::ListOffset {
            item_ix: 0,
            offset_in_item: px(0.),
        });
        cx.notify();
        self.act(
            async move { rt::api().chat_history(channel_id, Some(cursor)).await },
            |panel, result, _| {
                panel.older_loading = false;
                panel.sync_list();
                // The loading row goes (the view keeps its place: the next line moves up into it).
                if panel.lines.front().is_some_and(|l| l.loader) {
                    panel.lines.pop_front();
                    panel.list.splice(0..1, 0);
                    panel.list_known -= 1;
                    panel.older_extra = panel.older_extra.saturating_sub(1);
                }
                match result {
                    Ok(history) => {
                        let next = history.cursor().map(str::to_string);
                        let known: HashSet<String> =
                            panel.lines.iter().map(|l| l.id.clone()).collect();
                        let oldest = panel
                            .lines
                            .iter()
                            .find(|l| !l.notice && !l.id.is_empty())
                            .map(|l| l.ms)
                            .unwrap_or(i64::MAX);
                        let mut older: Vec<ChatLine> = history
                            .messages()
                            .iter()
                            .filter(|m| {
                                !known.contains(&m.id)
                                    && m.created_at_ms().is_none_or(|t| t <= oldest)
                            })
                            .map(ChatLine::from_message)
                            .collect();
                        panel.settle_replies(&mut older);
                        // Nothing new, or the same cursor again: that was the start.
                        if older.is_empty() || next.is_none() || next == panel.history_cursor {
                            panel.history_more = false;
                        }
                        panel.history_cursor = next;
                        let n = older.len();
                        for mut line in older.into_iter().rev() {
                            panel.seq += 1;
                            line.seq = panel.seq;
                            panel.track(&line);
                            panel.lines.push_front(Arc::new(line));
                        }
                        if n > 0 {
                            // Above the view: splicing them in before it keeps it where it is.
                            panel.list.splice(0..0, n);
                            panel.list_known += n;
                            panel.older_extra += n;
                            // The line that was first may continue the group above it now.
                            if panel.bubbles && panel.list_known > n {
                                panel.list.splice(n..n + 1, 1);
                            }
                        }
                    }
                    Err(e) => {
                        log::warn!("older chat history: {e}");
                        panel.flash(t("history_load_failed"), true);
                    }
                }
            },
            cx,
        );
    }

    /// Changes the lines `pick` chooses in place (re-measured: a deleted line may wrap differently); how many changed.
    fn edit_lines(
        &mut self,
        mut pick: impl FnMut(&ChatLine) -> bool,
        mut edit: impl FnMut(&mut ChatLine),
    ) -> usize {
        self.sync_list();
        let mut n = 0;
        for ix in 0..self.lines.len() {
            if pick(&self.lines[ix]) {
                edit(Arc::make_mut(&mut self.lines[ix]));
                self.list.splice(ix..ix + 1, 1);
                n += 1;
            }
        }
        n
    }

    /// The pinned message, who pinned it and when (folded, no unpin question pending).
    fn set_pinned(&mut self, pin: Option<Arc<ChatLine>>, by: Option<String>, at: Option<i64>) {
        self.pinned_by = by
            .filter(|b| !b.is_empty())
            .or_else(|| pin.as_ref().map(|p| p.name.to_string()));
        self.pinned_at = at;
        self.pinned = pin;
        self.pinned_expanded = false;
        self.unpin_confirm = false;
    }

    /// Scrolls to the message a reply answers and lights it up for a moment; a short note when it isn't loaded.
    fn jump_to_message(&mut self, id: &str, cx: &mut Context<Self>) {
        self.sync_list();
        let Some(ix) = self.lines.iter().position(|l| l.id == id) else {
            self.flash(
                tx!("chat_reply_not_loaded", "The original message isn't loaded"),
                false,
            );
            cx.notify();
            return;
        };
        // A couple of lines above it in view too, for context.
        self.list.scroll_to(gpui::ListOffset {
            item_ix: ix.saturating_sub(2),
            offset_in_item: px(0.),
        });
        self.paused = true;
        self.jump_highlight = Some((id.to_string(), Instant::now()));
        cx.notify();
    }

    /// What depends on the channel id and the account: standing, points, Kicks, rules, pinned gifts, the prediction.
    fn load_standing(&mut self, cx: &mut Context<Self>) {
        let Some(slug) = self.slug() else { return };
        self.session_epoch = session::epoch();
        let s = slug.clone();
        let rules_slug = slug.clone();
        self.act(
            async move { rt::api().chat_rules(&s).await },
            move |panel, result, _| {
                if let Ok(rules) = result {
                    let rules = rules.filter(|r| !r.trim().is_empty());
                    panel.rules_agreed = rules
                        .as_deref()
                        .is_none_or(|r| state::rules_agreed(&rules_slug, r));
                    panel.rules = rules;
                }
            },
            cx,
        );
        if let Some(channel_id) = self.channel_id {
            self.act(
                async move { rt::api().pinned_gifts(channel_id).await },
                |panel, result, _| {
                    if let Ok(gifts) = result {
                        panel.pinned_gifts = gifts;
                    }
                },
                cx,
            );
        }
        let s = slug.clone();
        self.act(
            async move { rt::api().latest_prediction(&s).await },
            |panel, result, _| {
                // An old, finished prediction isn't worth a card.
                if let Ok(Some(event)) = result {
                    if event.prediction.as_ref().is_some_and(|p| !p.is_finished()) {
                        panel.apply_prediction(event.prediction, event.user_vote);
                    }
                }
            },
            cx,
        );
        if !session::signed_in() {
            return;
        }
        let s = slug.clone();
        self.act(
            async move { rt::api().channel_me(&s).await },
            |panel, result, cx| match result {
                Ok(me) => {
                    let moderator = me.can_moderate();
                    panel.my_ban = me.banned.as_ref().map(|b| MyBan {
                        permanent: b.permanent,
                        until_ms: b
                            .expires_at
                            .as_deref()
                            .and_then(kciktv_core::format::parse_iso_millis),
                        reason: b.reason.clone(),
                    });
                    panel.set_celebration(me.celebrations.first().cloned());
                    panel.me = Some(me);
                    panel.load_own_look(cx);
                    if moderator {
                        // The reward queue's pending count, for its menu entry.
                        panel.load_queue_counts(cx);
                        panel.load_unban_count(cx);
                        panel.load_mod_emotes(cx);
                    }
                }
                Err(e) => log::warn!("channel me: {e}"),
            },
            cx,
        );
        self.refresh_points(cx);
        self.refresh_kicks(cx);
    }

    fn drain(&mut self, rx: Receiver<Incoming>, cx: &mut Context<Self>) {
        let generation = self.generation;
        cx.spawn(async move |this, cx| {
            let mut last_second = 0;
            let mut wait = settings::get().chat.refresh_ms;
            let mut rounds = 0u32;
            let mut busy = false;
            let mut holding = false;
            loop {
                // Lines pouring in come in bigger batches: fewer, fuller redraws.
                let pause = if busy {
                    wait.max(BUSY_REFRESH_MS)
                } else {
                    wait
                };
                cx.background_executor()
                    .timer(Duration::from_millis(pause.clamp(16, 2000)))
                    .await;
                rounds += 1;
                if rounds % 32 == 0 {
                    wait = settings::get().chat.refresh_ms;
                }
                let items: Vec<Incoming> = rx.try_iter().collect();
                let second = now_ms() / 1000;
                let tick = second != last_second;
                last_second = second;
                if items.is_empty() && !tick && !holding {
                    continue;
                }
                let alive = this.update(cx, |panel, cx| {
                    if panel.generation != generation {
                        return None;
                    }
                    // Settings may have changed while the panel wasn't drawn (full screen, theater).
                    panel.refresh_view();
                    // Only new messages: they can wait while nobody can see them come in.
                    let only_messages = items
                        .iter()
                        .all(|i| matches!(i, Incoming::Event(ChatEvent::Message(_))));
                    let some = !items.is_empty();
                    let mut changed = !items.is_empty();
                    for item in items {
                        panel.apply(item, cx);
                    }
                    changed |= panel.release_held(cx);
                    panel.sync_list();
                    if tick {
                        panel.lines_per_s = std::mem::take(&mut panel.rate_count);
                        if panel.ticking() {
                            changed = true;
                        }
                    }
                    let hidden = panel.paused || panel.sheet_covers();
                    if changed
                        && only_messages
                        && hidden
                        && panel.last_draw.elapsed() < HIDDEN_REDRAW
                    {
                        panel.deferred = true;
                    } else if changed
                        || (panel.deferred && panel.last_draw.elapsed() >= HIDDEN_REDRAW)
                    {
                        panel.deferred = false;
                        if only_messages && (some || holding) && !tick {
                            panel.msg_only.set(true);
                        }
                        cx.notify();
                    }
                    Some((panel.lines_per_s > BUSY_LINES_PER_S, !panel.held.is_empty()))
                });
                match alive {
                    Ok(Some((now_busy, now_holding))) => {
                        busy = now_busy;
                        holding = now_holding;
                    }
                    _ => return,
                }
                // The observers ran as that update ended: the next change is any again.
                let _ = this.update(cx, |panel, _| panel.msg_only.set(false));
            }
        })
        .detach();
    }

    /// An open sheet hides the messages (all but the settings drawer, which sits under them, and docked ones).
    fn sheet_covers(&self) -> bool {
        !self.docked
            && self.sheet.is_some_and(|s| !s.is_drawer())
            && !self.card_side()
            && !self.card_hugs()
    }

    /// The user card over the chat, as tall as it is (the messages stay in sight under it).
    pub(super) fn card_hugs(&self) -> bool {
        !self.docked && self.sheet == Some(Sheet::User) && !self.card_side()
    }

    /// The user card squeezes the conversation from the right (a wide Chats page) instead of covering it.
    pub(super) fn card_side(&self) -> bool {
        self.side_room && self.bubbles && !self.docked && self.sheet == Some(Sheet::User)
    }

    /// The open sheet shows the toasts instead of the chat: one docked outside or covering the list (not the settings drawer).
    fn sheet_has_flash(&self) -> bool {
        self.sheet.is_some_and(|s| !s.is_drawer())
    }

    fn sheet_inside(&self) -> bool {
        self.sheet.is_some_and(|s| !self.docked || s.is_drawer())
    }

    /// Open sheets outside the panel (the host draws them with a [`dock::SheetDock`]) or in it.
    pub fn set_docked(&mut self, docked: bool, cx: &mut Context<Self>) {
        if self.docked != docked {
            self.docked = docked;
            self.fit_ext_panel(cx);
            cx.notify();
        }
    }

    /// Whether the ⋯ menu offers a window of its own (beside the stream, not in one already).
    pub fn set_can_pop_out(&mut self, can: bool, cx: &mut Context<Self>) {
        if self.can_pop_out != can {
            self.can_pop_out = can;
            cx.notify();
        }
    }

    /// Shown in the mod view or back beside the stream.
    pub fn set_mod_view(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.mod_view != on {
            self.mod_view = on;
            cx.notify();
        }
    }

    /// The moderator's widgets' content: loaded the first time it shows.
    pub fn mod_pane_load(&mut self, pane: ModPane, cx: &mut Context<Self>) {
        match pane {
            ModPane::Activity if matches!(self.activity, Load::Idle) => self.load_activity(cx),
            ModPane::ModLog if matches!(self.modlog, Load::Idle) => self.load_modlog(cx),
            ModPane::Bans if matches!(self.bans, Load::Idle) => self.load_bans(cx),
            ModPane::Queue if matches!(self.queue, Load::Idle) => self.load_queue(cx),
            ModPane::StreamInfo
                if self.stream_category.is_none() && self.stream_mature.is_none() =>
            {
                self.load_stream_info(cx)
            }
            _ => {}
        }
    }

    /// A widget's refresh button.
    pub fn mod_pane_reload(&mut self, pane: ModPane, cx: &mut Context<Self>) {
        match pane {
            ModPane::Activity => self.load_activity(cx),
            ModPane::ModLog => self.load_modlog(cx),
            ModPane::Bans => self.load_bans(cx),
            ModPane::Queue => self.load_queue(cx),
            ModPane::StreamInfo => self.load_stream_info(cx),
            ModPane::ChannelActions => self.refresh_chat_settings_now(cx),
            ModPane::Chatters => {}
        }
    }

    /// What a sheet's title bar shows besides its title: the feeds' count and filter, the ban list's count.
    fn sheet_head_extra(
        &mut self,
        sheet: Sheet,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        match sheet {
            Sheet::ModLog | Sheet::Activity => Some(self.feed_head(sheet, cx).into_any_element()),
            Sheet::Bans => match &self.bans {
                Load::Ready(items) => Some(sheets::count_badge(items.len()).into_any_element()),
                _ => None,
            },
            _ => None,
        }
    }

    /// The same for a mod view widget's title bar.
    pub fn mod_pane_head(
        &mut self,
        pane: ModPane,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        match pane {
            ModPane::Activity => self.sheet_head_extra(Sheet::Activity, cx),
            ModPane::ModLog => self.sheet_head_extra(Sheet::ModLog, cx),
            ModPane::Bans => self.sheet_head_extra(Sheet::Bans, cx),
            ModPane::Chatters => Some(sheets::count_badge(self.chatters.len()).into_any_element()),
            // Editing opens over the window (as Kick's).
            ModPane::StreamInfo => Some(
                glass_button("stream-edit", "pencil", tx!("mod_edit", "Edit"), false)
                    .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                        panel.load_top_categories(cx);
                        stream_editor::open(cx.entity(), cx);
                    }))
                    .into_any_element(),
            ),
            _ => None,
        }
    }

    /// A widget's content (its frame is the mod view's).
    pub fn mod_pane_body(
        &mut self,
        pane: ModPane,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        match pane {
            ModPane::Activity => self.feed_sheet(Sheet::Activity, cx),
            ModPane::ModLog => self.feed_sheet(Sheet::ModLog, cx),
            ModPane::StreamInfo => self.stream_info_section(false, cx).into_any_element(),
            ModPane::ChannelActions => {
                self.ensure_custom_input(window, cx);
                self.channel_actions_section(cx).into_any_element()
            }
            ModPane::Queue => self.queue_sheet(cx),
            ModPane::Bans => self.bans_sheet(cx),
            ModPane::Chatters => self.chatters_sheet(cx),
        }
    }

    /// A mod view widget scrolled near its end: more of its rows, when it has more.
    pub fn mod_pane_more(&mut self, pane: ModPane, cx: &mut Context<Self>) {
        let (slot, load) = match pane {
            ModPane::Activity => (0, &self.activity),
            ModPane::ModLog => (1, &self.modlog),
            _ => return,
        };
        let total = match load {
            Load::Ready(all) => all.len(),
            _ => 0,
        };
        if self.feed_limit[slot] < total {
            self.feed_limit[slot] += FEED_PAGE;
            cx.notify();
        }
    }

    /// The last change was only the emote clock's next frame (see `anim_only`).
    pub fn anim_only(&self) -> bool {
        self.anim_only.get()
    }

    /// The last change was only new chat lines (see `msg_only`).
    pub fn msg_only(&self) -> bool {
        self.msg_only.get()
    }

    /// A sheet (or an extension's panel) is open and drawn outside the panel.
    pub fn docked_sheet_open(&self) -> bool {
        self.docked && (self.sheet.is_some_and(|s| !s.is_drawer()) || self.ext_open.is_some())
    }

    /// An extension's panel is what's open outside the panel (its column is wider).
    pub fn docked_ext_open(&self) -> bool {
        self.docked && self.ext_open.is_some()
    }

    /// The open sheet, for the dock outside the panel.
    fn docked_sheet(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        if !self.docked {
            return None;
        }
        // An extension's panel, as a sheet is (the page's column beside the chat, or under the player).
        if let Some((_, view, _)) = self.ext_open.clone() {
            return Some(
                div()
                    .id("chat-ext-docked")
                    .size_full()
                    .child(view)
                    .into_any_element(),
            );
        }
        // Drawers open in the chat itself.
        let sheet = self.sheet.filter(|s| !s.is_drawer())?;
        Some(self.render_sheet(sheet, window, cx))
    }

    /// Something on screen counts down (redrawn every second).
    fn ticking(&mut self) -> bool {
        if self
            .flash
            .as_ref()
            .is_some_and(|(_, _, at)| at.elapsed() > Duration::from_secs(5))
        {
            self.flash = None;
        }
        if self
            .points_pop
            .as_ref()
            .is_some_and(|(_, at, _)| at.elapsed() > Duration::from_secs(3))
        {
            self.points_pop = None;
        }
        // A jumped-to line's light goes after two seconds.
        let mut lit = false;
        if let Some((_, at)) = &self.jump_highlight {
            lit = true;
            if at.elapsed() > Duration::from_secs(2) {
                self.jump_highlight = None;
            }
        }
        self.expire_live();
        // The follow-age countdown moves by the minute.
        let follow = self.follow_wait();
        let follow_moved = follow != self.follow_wait_shown;
        self.follow_wait_shown = follow;
        lit || follow_moved
            || self.poll.is_some()
            || self.prediction.is_some()
            || self.flash.is_some()
            || self.points_pop.is_some()
            || self.my_ban.is_some()
            || self.slow_wait().is_some()
            || (!self.pinned_gifts.is_empty() && self.view.pinned_gifts)
    }

    /// The layer over the messages that floating emotes rise in (empty unless they're on).
    fn floating_layer(&self) -> gpui::AnyElement {
        gpui::AnyView::from(self.floating.clone()).into_any_element()
    }

    /// Counts a message toward an emote combo: the same emote alone from different people in a row.
    fn count_combo(&mut self, line: &ChatLine, cx: &mut Context<Self>) {
        if !self.view.combos || line.name.is_empty() {
            return;
        }
        let Some(id) = line.single_emote() else {
            return;
        };
        let Some(url) = line.tokens.iter().find_map(|t| match t {
            Token::Emote { url, .. } => Some(url.clone()),
            _ => None,
        }) else {
            return;
        };
        let sender = line.name.to_lowercase();
        match &mut self.combo {
            Some(c) if c.emote == id && c.live() => {
                // Only someone new keeps it going: one person repeating it doesn't.
                if c.senders.contains(&sender) {
                    return;
                }
                c.senders.push(sender);
                c.last = Instant::now();
            }
            Some(c) if c.showing() => return,
            _ => {
                self.combo = Some(Combo {
                    emote: id,
                    url,
                    senders: vec![sender],
                    last: Instant::now(),
                });
                return;
            }
        }
        if self.combo.as_ref().is_some_and(Combo::showing) {
            // Gone once no one adds to it for a while.
            cx.spawn(async move |panel, cx| {
                cx.background_executor()
                    .timer(COMBO_WINDOW + Duration::from_millis(60))
                    .await;
                let _ = panel.update(cx, |panel, cx| {
                    if panel.combo.as_ref().is_some_and(|c| !c.live()) {
                        panel.combo = None;
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }

    /// The combo pill: the emote, how many joined in, and "COMBO"; it pops with each new one.
    fn combo_pill(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        use gpui::AnimationExt as _;
        let c = self.combo.as_ref().filter(|c| c.showing())?;
        let side = images::small_side(self.view.emote_h);
        let picture = match frames::peek(&c.url, side) {
            Some(frames) if self.view.animated => Some(gpui::img(frames.at(self.anim_ms))),
            _ => images::still(&c.url, 28., cx).map(gpui::img),
        };
        let count = c.senders.len();
        // Small and quiet: the emote and its count, on a dark chip at the right.
        let pill = div()
            .flex()
            .items_center()
            .gap(px(5.))
            .h(px(28.))
            .pl(px(4.))
            .pr(px(10.))
            .rounded_full()
            .bg(theme::alpha(0x000000, 0.62))
            .border_1()
            .border_color(theme::edge())
            .when_some(picture, |d, p| d.child(p.h(px(20.)).max_w(px(60.))))
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme::accent())
                    .child(SharedString::from(format!("×{count}"))),
            );
        Some(
            div()
                .absolute()
                .bottom(px(if self.paused { 120. } else { 84. }))
                .right(px(10.))
                .child(
                    div().child(pill).with_animation(
                        (
                            "chat-combo",
                            (c.emote as u64).wrapping_mul(1000) + count as u64,
                        ),
                        gpui::Animation::new(Duration::from_millis(160))
                            .with_easing(gpui::ease_out_quint()),
                        |d, t| d.opacity(0.5 + 0.5 * t).mt(px((1. - t) * 6.)),
                    ),
                )
                .into_any_element(),
        )
    }

    /// Sends a new line's emotes (a few) floating up over the chat, when that's on.
    fn float_emotes(&mut self, line: &ChatLine, cx: &mut Context<Self>) {
        let mut sent: Vec<&SharedString> = Vec::new();
        for token in line.tokens.iter() {
            let Token::Emote { url, .. } = token else {
                continue;
            };
            if sent.len() >= 3 || sent.contains(&url) {
                continue;
            }
            sent.push(url);
            // Its frames are decoded once, shared with the chat lines.
            let Some(image) = images::get(url, cx) else {
                continue;
            };
            let side = images::small_side(self.view.emote_h);
            if let frames::Got::Ready(_) = frames::get(url, &image, side, cx, |_| {}) {
                let url = url.clone();
                self.floating
                    .update(cx, |layer, cx| layer.add(url, side, cx));
            }
        }
    }

    /// Shows a new message (and sends its emotes floating, when that's on).
    fn show_message(&mut self, line: ChatLine, cx: &mut Context<Self>) {
        if self.view.floating {
            self.float_emotes(&line, cx);
        }
        self.count_combo(&line, cx);
        self.push(line);
    }

    /// Whether `line`'s emotes can be drawn now; starts loading the rest (redrawing the panel when they're in).
    fn emotes_ready(&self, line: &ChatLine, cx: &mut Context<Self>) -> bool {
        let mut ready = true;
        for token in line.tokens.iter() {
            let Token::Emote { url, .. } = token else {
                continue;
            };
            match images::get(url, cx) {
                Some(image) if self.view.animated => {
                    let panel = cx.weak_entity();
                    let side = images::small_side(self.view.emote_h);
                    if let frames::Got::Pending = frames::get(url, &image, side, cx, move |cx| {
                        drop(panel.update(cx, |_, cx| cx.notify()))
                    }) {
                        ready = false;
                    }
                }
                Some(_) => {}
                // Not here yet (a broken one doesn't hold the line: it shows its name).
                None => ready &= images::failed(url),
            }
        }
        ready
    }

    /// Shows the waiting messages whose emotes came in (or that waited long enough), in order; whether any did.
    fn release_held(&mut self, cx: &mut Context<Self>) -> bool {
        let mut any = false;
        while let Some((line, at)) = self.held.front() {
            if at.elapsed() < EMOTE_HOLD && !self.emotes_ready(line, cx) {
                break;
            }
            let (line, _) = self.held.pop_front().unwrap();
            self.show_message(line, cx);
            any = true;
        }
        any
    }

    fn push(&mut self, mut line: ChatLine) {
        // Whether it animates in is settled as it arrives: a chat turning busy mid-animation doesn't cut
        // lines short (they'd pop to their end).
        let animate = self.animate_entries();
        self.track(&line);
        self.rate_count += 1;
        self.seq += 1;
        line.seq = self.seq;
        line.arrived = animate.then(Instant::now);
        if self.paused && !line.notice {
            self.unseen += 1;
        }
        self.lines.push_back(Arc::new(line));
        // Older history being read (scrolled up) stays until the view goes back down.
        let keep = KEEP + if self.paused { self.older_extra } else { 0 };
        while self.lines.len() > keep {
            self.lines.pop_front();
            self.list_trim += 1;
            self.list_dirty = self.list_dirty.map(|d| d.saturating_sub(1));
        }
    }

    /// Remembers who chats, for the chatters list and @ completion.
    fn track(&mut self, line: &ChatLine) {
        if line.notice || line.name.is_empty() {
            return;
        }
        // A long busy stream: people quiet for half an hour leave the list.
        if self.chatters.len() > 5_000 {
            let since = now_ms() - 30 * 60_000;
            self.chatters.retain(|_, c| c.last_ms >= since);
        }
        let entry = self.chatters.entry(line.name.to_lowercase()).or_default();
        entry.name = line.name.clone();
        entry.slug = line.slug.clone();
        entry.color = line.color.clone();
        entry.badges = line.badges.clone();
        entry.last_ms = entry.last_ms.max(line.ms);
        entry.messages += 1;
        if let Some(level) = line
            .raw
            .as_ref()
            .and_then(|m| m.sender.as_ref())
            .and_then(|s| {
                s.badges_v2()
                    .iter()
                    .filter_map(|b| b.metadata.as_ref()?.level)
                    .max()
            })
        {
            entry.level = level;
        }
    }

    /// The message `line` answers, if received here (in `batch`, or the chat's lines).
    fn original_of(&self, line: &ChatLine, batch: &[ChatLine]) -> Option<Original> {
        let id = line.reply_id.as_deref()?;
        let o = batch
            .iter()
            .find(|l| l.id == id)
            .or_else(|| self.lines.iter().rev().find(|l| l.id == id).map(|l| l.as_ref()))
            .or_else(|| self.held.iter().find(|(l, _)| l.id == id).map(|(l, _)| l))?;
        Some(Original {
            name: o.name.clone(),
            tokens: o.tokens.clone(),
            plain: o.plain.clone(),
            mine: self.is_me(Some(o.sender_id), &o.name),
        })
    }

    /// [`ChatLine::settle_reply`] for each reply in a history page, against the page and the chat's lines.
    fn settle_replies(&self, batch: &mut [ChatLine]) {
        for i in 0..batch.len() {
            if let Some(original) = self.original_of(&batch[i], batch) {
                batch[i].settle_reply(original);
            }
        }
    }

    fn is_me(&self, id: Option<i64>, name: &str) -> bool {
        let Some(me) = session::user() else {
            return false;
        };
        id.is_some_and(|id| id == me.id)
            || (!name.is_empty() && name.eq_ignore_ascii_case(&me.username))
    }

    fn apply(&mut self, item: Incoming, cx: &mut Context<Self>) {
        let event = match item {
            Incoming::Status(conn) => {
                match conn {
                    Conn::Connected => {
                        if self.connected_once {
                            if let Some(at) = self.disconnected_at.take() {
                                self.missed_since = Some(at);
                            }
                        }
                        self.connected_once = true;
                        self.gave_up = false;
                        self.status = None;
                    }
                    Conn::Disconnected(reason) => {
                        self.disconnected_at.get_or_insert_with(now_ms);
                        self.status = Some(if reason.is_empty() {
                            tx!("chat_disconnected", "Disconnected")
                        } else {
                            txf!("chat_disconnected_reason", "Disconnected: %s", reason)
                        });
                    }
                    Conn::Reconnecting(attempt, max) => {
                        self.disconnected_at.get_or_insert_with(now_ms);
                        self.status = Some(txf!(
                            "chat_reconnecting",
                            "Reconnecting (%1$d/%2$d)…",
                            attempt,
                            max
                        ));
                    }
                    Conn::GaveUp => {
                        self.gave_up = true;
                        self.status = Some(tx!("chat_unavailable", "Chat is unavailable"));
                    }
                }
                return;
            }
            Incoming::Feed(modlog, mut entry) => {
                // A new unban request: one more waiting.
                if modlog && entry.kind.eq_ignore_ascii_case(feed::UNBAN_REQUEST) {
                    self.unban.total = self.unban.total.map(|t| t + 1);
                }
                // Newest first, as the REST list; only once the list is in (it loads fresh when opened).
                let list = if modlog {
                    &mut self.modlog
                } else {
                    &mut self.activity
                };
                if let Load::Ready(entries) = list {
                    if entry.created_at.is_none() {
                        entry.created_at = Some(
                            chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                        );
                    }
                    entries.insert(0, entry);
                    entries.truncate(300);
                }
                return;
            }
            Incoming::Event(e) => e,
        };
        match event {
            ChatEvent::Message(m) if m.is_displayable() => {
                if self.lines.iter().rev().take(50).any(|l| l.id == m.id)
                    || self.held.iter().any(|(l, _)| l.id == m.id)
                {
                    return;
                }
                let mut line = ChatLine::from_message(&m);
                let mine = self.is_me(Some(line.sender_id), &line.name);
                // The echo of a message you sent: it takes the place of its local line.
                if mine && self.confirm_local(&line) {
                    return;
                }
                if let Some(original) = self.original_of(&line, &[]) {
                    line.settle_reply(original);
                }
                // Your name without "@".
                if !line.mention && !mine && self.view.nick {
                    if let Some(me) = session::user() {
                        let named = line.parts.iter().any(|p| matches!(p, ContentPart::Text(t) if commands::nick_in(t, &me.username)));
                        if named {
                            line.mention = true;
                        }
                    }
                }
                if line.mention && !mine {
                    self.on_mention(&line);
                }
                // In order: behind any line still waiting, and itself waiting for its emotes.
                if self.held.is_empty() && self.emotes_ready(&line, cx) {
                    self.show_message(line, cx);
                } else {
                    self.held.push_back((line, Instant::now()));
                }
            }
            ChatEvent::MessageDeleted(d) => {
                if let Some(id) = d.message_id() {
                    // Kept, struck through, with why when Kick's AI removed it.
                    let mark = |line: &mut ChatLine| {
                        line.deleted = true;
                        line.ai_moderated = d.ai_moderated;
                        line.violated_rules = d.violated_rules.clone();
                    };
                    for (line, _) in self.held.iter_mut() {
                        if line.id == id {
                            mark(line);
                        }
                    }
                    self.edit_lines(|l| l.id == id && !l.deleted, mark);
                    if self.pinned.as_ref().is_some_and(|p| p.id == id) {
                        self.set_pinned(None, None, None);
                    }
                }
            }
            ChatEvent::UserBanned(b) => {
                let name = b.username().to_string();
                let by = b.moderator().to_string();
                let text = match (b.permanent, by.is_empty()) {
                    (true, true) => txf!("chat_line_banned", "%s was banned", name),
                    (true, false) => {
                        txf!("chat_user_banned_by", "%1$s was banned by %2$s", name, by)
                    }
                    (false, true) => {
                        txf!(
                            "chat_user_timed_out",
                            "%1$s was timed out for %2$s",
                            name,
                            span(b.duration.unwrap_or(0) * 60)
                        )
                    }
                    (false, false) => txf!(
                        "chat_user_timed_out_by",
                        "%1$s was timed out for %2$s by %3$s",
                        name,
                        span(b.duration.unwrap_or(0) * 60),
                        by
                    ),
                };
                if self.is_me(b.user.as_ref().and_then(|u| u.id), &name) {
                    self.my_ban = Some(MyBan {
                        permanent: b.permanent,
                        until_ms: b
                            .expires_at
                            .as_deref()
                            .and_then(kciktv_core::format::parse_iso_millis)
                            .or_else(|| b.duration.map(|m| now_ms() + m * 60_000)),
                        reason: None,
                    });
                }
                // Their earlier messages go too.
                let theirs = |l: &ChatLine| {
                    !l.deleted
                        && !l.notice
                        && l.system.is_none()
                        && l.name.eq_ignore_ascii_case(&name)
                };
                for (line, _) in self.held.iter_mut() {
                    if theirs(line) {
                        line.deleted = true;
                    }
                }
                self.edit_lines(theirs, |l| l.deleted = true);
                let icon = if b.permanent { "ban" } else { "hourglass" };
                self.push(ChatLine::event(text, icon, &[&name, &by]));
            }
            ChatEvent::UserUnbanned(u) => {
                if self.is_me(u.user.as_ref().and_then(|s| s.id), u.username()) {
                    self.my_ban = None;
                }
                // Who lifted it, when Kick says (it names them like a ban's line does).
                let by = u
                    .unbanned_by
                    .as_ref()
                    .and_then(|m| m.username.as_deref())
                    .filter(|m| !m.is_empty());
                match by {
                    Some(by) => {
                        let text = txf!(
                            "chat_user_unbanned_by",
                            "%1$s was unbanned by %2$s",
                            u.username(),
                            by
                        );
                        self.push(ChatLine::event(text, "check", &[u.username(), by]));
                    }
                    None => {
                        let text = txf!("chat_line_unbanned", "%s was unbanned", u.username());
                        self.push(ChatLine::event(text, "check", &[u.username()]));
                    }
                }
            }
            ChatEvent::ChatroomClear(_) => self.clear_chat(),
            ChatEvent::PinnedMessageCreated(p) => {
                let pin = p
                    .message
                    .as_ref()
                    .map(|m| Arc::new(ChatLine::from_message(m)));
                let by = p.pinned_by.as_ref().and_then(|s| s.username.clone());
                self.set_pinned(pin, by, Some(now_ms()));
                self.show_live(live_strip::LiveTab::Pinned);
            }
            ChatEvent::PinnedMessageDeleted => self.set_pinned(None, None, None),
            ChatEvent::ChatroomUpdated(u) => {
                let before = self.room.clone();
                if u.apply_to(&mut self.room) {
                    self.announce_room_change(&before);
                }
            }
            ChatEvent::ChatModeChanged(c) => {
                let changed = c.apply_to(&mut self.room);
                let by =
                    c.by.as_ref()
                        .and_then(|u| u.username.clone())
                        .filter(|u| !u.is_empty());
                self.announce_mode(c.mode, c.enabled, by, changed);
            }
            ChatEvent::StreamerIsLive(_) => cx.emit(ChatPanelEvent::WentLive),
            ChatEvent::LivestreamUpdated(u) => {
                if let Some(ls) = u.livestream {
                    let title = ls.session_title.filter(|t| !t.is_empty());
                    let category = ls
                        .categories
                        .into_iter()
                        .next()
                        .map(|c| c.name)
                        .filter(|c| !c.is_empty());
                    if title.is_some() || category.is_some() {
                        cx.emit(ChatPanelEvent::StreamUpdated { title, category });
                    }
                }
            }
            ChatEvent::Subscription(sub) => {
                let months = sub.months();
                let text = if months > 1 {
                    txf!(
                        "chat_sys_resub",
                        "%1$s subscribed for %2$d months!",
                        sub.username,
                        months
                    )
                } else {
                    txf!("chat_sys_sub", "%s subscribed!", sub.username)
                };
                self.push(ChatLine::event(text, "star", &[&sub.username]));
            }
            ChatEvent::GiftedSubscriptions(g) => {
                self.leaderboard.gifted(leaderboard::Tab::Subs);
                // The gift (with the gifter's total here), then a line for each one who got a sub.
                let n = g.gifted_usernames.len();
                let gifter = g.gifter().to_string();
                let text = if n > 1 {
                    txf!(
                        "chat_gifted_subs_plural",
                        "%1$s has gifted %2$d subscriptions to the community! They have gifted a total of %3$d subscriptions in this channel.",
                        gifter,
                        n,
                        g.gifter_total()
                    )
                } else {
                    txf!(
                        "chat_gifted_sub_single",
                        "%1$s has gifted a subscription to the community! They have gifted a total of %2$d subscriptions in this channel.",
                        gifter,
                        g.gifter_total()
                    )
                };
                self.push(ChatLine::event(text, "gift", &[&gifter]));
                for to in &g.gifted_usernames {
                    let text = txf!(
                        "chat_gifted_sub_individual",
                        "%1$s has gifted a subscription to %2$s!",
                        gifter,
                        to
                    );
                    self.push(ChatLine::event(text, "heart", &[&gifter, to]));
                }
            }
            ChatEvent::StreamHosted(h) => {
                if let Some(host) = h.host_username() {
                    let viewers = h.viewers();
                    let text = if viewers > 0 {
                        txf!(
                            "chat_sys_host_viewers",
                            "%1$s is hosting with %2$d viewers",
                            host,
                            viewers
                        )
                    } else {
                        txf!("chat_sys_host", "%s is hosting", host)
                    };
                    self.push(ChatLine::event(text, "tv", &[host]));
                }
            }
            ChatEvent::Unknown { event, data } => {
                if let Some(extra) = kciktv_core::api_chat::parse_extra(&event, &data) {
                    self.apply_extra(extra, cx);
                }
            }
            _ => {}
        }
    }

    fn apply_extra(&mut self, extra: ExtraEvent, _cx: &mut Context<Self>) {
        match extra {
            ExtraEvent::PollUpdate(poll) => {
                let keep_vote = self
                    .poll
                    .as_ref()
                    .filter(|(p, _)| p.title == poll.title)
                    .and_then(|(p, _)| p.voted_option_id);
                let mut poll = poll;
                if poll.voted_option_id.is_none() {
                    poll.voted_option_id = keep_vote;
                    poll.has_voted |= keep_vote.is_some();
                }
                if self
                    .poll
                    .as_ref()
                    .is_none_or(|(p, _)| p.title != poll.title)
                {
                    self.show_live(live_strip::LiveTab::Poll);
                }
                self.poll = Some((poll, Instant::now()));
            }
            ExtraEvent::PollDelete => self.poll = None,
            ExtraEvent::Goal(goal) => {
                if let Some(slug) = self.slug() {
                    if let Load::Ready(list) = &mut self.extras.tools.goals {
                        list.retain(|g| g.id != goal.id);
                        list.push(goal.clone());
                    }
                    if crate::chat::goals::apply(&slug, goal) {
                        self.show_live(live_strip::LiveTab::Goals);
                    }
                    _cx.refresh_windows();
                }
            }
            ExtraEvent::Prediction(event) => {
                self.apply_prediction(event.prediction, event.user_vote)
            }
            ExtraEvent::RewardRedeemed(r) => {
                // Drawn as the reward's card; the text is for copying and the mentions inbox.
                let input = r
                    .user_input
                    .as_deref()
                    .filter(|i| !i.is_empty())
                    .map(|i| format!(": {i}"))
                    .unwrap_or_default();
                let text = txf!(
                    "chat_sys_reward",
                    "%1$s redeemed %2$s",
                    r.username,
                    r.reward_title
                );
                let mut line = ChatLine::system(format!("{text}{input}"), "points");
                self.on_reward_redeemed(&r, _cx);
                line.reward = Some(Arc::new(r));
                self.push(line);
            }
            ExtraEvent::PointsUpdated(p) => {
                if p.channel_id.is_none() || p.channel_id == self.channel_id {
                    if p.points > 0 && self.points.is_some() {
                        self.seq += 1;
                        self.points_pop = Some((p.points, Instant::now(), self.seq));
                    }
                    self.points = Some(p.balance);
                }
            }
            ExtraEvent::KicksGifted(g) => {
                self.leaderboard.gifted(leaderboard::Tab::Kicks);
                let sender = g
                    .sender
                    .as_ref()
                    .map(|s| s.username.clone())
                    .unwrap_or_default();
                let (name, amount) = g
                    .gift
                    .as_ref()
                    .map(|g| (g.name.clone(), g.amount))
                    .unwrap_or_default();
                let message = g
                    .message
                    .as_deref()
                    .filter(|m| !m.is_empty())
                    .map(|m| format!(": {m}"))
                    .unwrap_or_default();
                let text = txf!(
                    "chat_sys_kicks",
                    "%1$s sent %2$s (%3$d Kicks)",
                    sender,
                    name,
                    amount
                );
                let mut line = ChatLine::system(format!("{text}{message}"), "zap");
                line.kicks = Some(Arc::new(g.clone()));
                self.push(line);
                if g.expires_at.is_some()
                    || g.gift
                        .as_ref()
                        .and_then(|g| g.pinned_time)
                        .is_some_and(|t| t > 0)
                {
                    let mut g = g;
                    if g.expires_at.is_none() {
                        let secs = g.gift.as_ref().and_then(|g| g.pinned_time).unwrap_or(0);
                        g.expires_at =
                            Some(kciktv_core::format::to_iso_string(now_ms() + secs * 1000));
                    }
                    self.pinned_gifts.insert(0, g);
                }
            }
        }
    }

    /// Swaps your local line for Kick's confirmed message (by send reference, else text), keeping its place; whether found.
    fn confirm_local(&mut self, line: &ChatLine) -> bool {
        let pending = |l: &ChatLine| l.id.starts_with("local_") && l.status != SendStatus::Failed;
        let ix = line
            .message_ref
            .as_ref()
            .and_then(|r| {
                self.lines
                    .iter()
                    .rposition(|l| pending(l) && l.message_ref.as_ref() == Some(r))
            })
            .or_else(|| {
                self.lines
                    .iter()
                    .rposition(|l| pending(l) && l.content.trim() == line.content.trim())
            });
        let Some(ix) = ix else { return false };
        self.sync_list();
        let old = &self.lines[ix];
        let confirmed = ChatLine {
            seq: old.seq,
            ms: old.ms,
            time: old.time.clone(),
            time_s: old.time_s.clone(),
            status: SendStatus::Sent,
            ..line.clone()
        };
        self.track(&confirmed);
        self.lines[ix] = Arc::new(confirmed);
        self.list.splice(ix..ix + 1, 1);
        true
    }

    /// Sends a failed message again (its line starts over as "sending").
    fn retry_line(&mut self, line: &ChatLine, cx: &mut Context<Self>) {
        let Some(chatroom) = self.target.as_ref().map(|t| t.chatroom_id) else {
            return;
        };
        let seq = line.seq;
        let message_ref = now_ms().to_string();
        let new_ref = message_ref.clone();
        self.edit_lines(
            |l| l.seq == seq,
            |l| {
                l.status = SendStatus::Sending;
                l.id = format!("local_{new_ref}");
                l.message_ref = Some(new_ref.clone());
            },
        );
        self.send_local(
            chatroom,
            line.content.clone(),
            line.retry_reply.clone(),
            message_ref,
            cx,
        );
        cx.notify();
    }

    /// Takes a failed message out of the chat.
    fn remove_line(&mut self, seq: u64, cx: &mut Context<Self>) {
        self.sync_list();
        if let Some(ix) = self.lines.iter().position(|l| l.seq == seq) {
            self.lines.remove(ix);
            self.list.splice(ix..ix + 1, 0);
            self.list_known -= 1;
        }
        cx.notify();
    }

    /// Sends a message whose local line is already shown (`message_ref` ties them), marking it sent, confirmed or failed.
    fn send_local(
        &mut self,
        chatroom: i64,
        text: String,
        reply: Option<ReplyTarget>,
        message_ref: String,
        cx: &mut Context<Self>,
    ) {
        crate::system::analytics::event("chat_message_sent");
        let body = text.clone();
        let r = message_ref.clone();
        self.act(
            async move {
                rt::api()
                    .send_chat_message_with_ref(chatroom, &body, reply.as_ref(), &r)
                    .await
            },
            move |panel, result, cx| {
                let this_ref = Some(message_ref.clone());
                let ours = |l: &ChatLine| l.id.starts_with("local_") && l.message_ref == this_ref;
                match result {
                    Ok(echo) => {
                        // Kick's answer is the message itself: confirmed now, unless the socket was quicker.
                        let confirmed = echo
                            .filter(|m| m.is_displayable())
                            .map(|m| ChatLine {
                                message_ref: Some(message_ref.clone()),
                                ..ChatLine::from_message(&m)
                            })
                            .is_some_and(|line| panel.confirm_local(&line));
                        if !confirmed {
                            panel.edit_lines(
                                |l| ours(l) && l.status == SendStatus::Sending,
                                |l| l.status = SendStatus::Sent,
                            );
                        }
                        panel.last_sent = Some(Instant::now());
                        state::use_emotes(
                            &panel.slug().unwrap_or_default(),
                            kciktv_core::chat::tokenize_content(&text)
                                .into_iter()
                                .filter_map(|p| match p {
                                    ContentPart::Emote { id, name, url } => {
                                        Some(state::RecentEmote {
                                            tag: format!("[emote:{id}:{name}]"),
                                            url,
                                        })
                                    }
                                    _ => None,
                                })
                                .collect(),
                        );
                        if settings::get().chat.random_name_color {
                            panel.random_name_color(cx);
                        }
                    }
                    Err(e) => {
                        log::warn!("sending a chat message failed: {e}");
                        panel.edit_lines(ours, |l| l.status = SendStatus::Failed);
                        let (text, banned) = composer::send_error_text(&e);
                        // (`e` is Kick's error code, e.g. BANNED_USER_ERROR.)
                        if banned && panel.my_ban.is_none() {
                            panel.my_ban = Some(MyBan {
                                permanent: true,
                                until_ms: None,
                                reason: None,
                            });
                        }
                        panel.send_error = Some(text);
                        // A mode we missed (subscribers / followers only) shows up in the field's icons
                        // at once; the fresh settings then confirm it.
                        match e.trim() {
                            "SUBSCRIBERS_ONLY_ERROR" => panel.room.subscribers_mode = Some(true),
                            "FOLLOWERS_ONLY_ERROR" => panel.room.followers_mode = Some(true),
                            "SLOW_MODE_ERROR" => panel.room.slow_mode = Some(true),
                            _ => {}
                        }
                        if let Some(id) = panel.channel_id {
                            panel.refresh_chat_settings(id, cx);
                        }
                    }
                }
            },
            cx,
        );
    }

    /// A moderator cleared the chat: the lines are put aside (a row offers them back).
    fn clear_chat(&mut self) {
        let mut gone: Vec<Arc<ChatLine>> = self
            .lines
            .drain(..)
            .filter(|l| !l.loader && l.restore.is_none())
            .collect();
        for (mut line, _) in self.held.drain(..) {
            self.seq += 1;
            line.seq = self.seq;
            gone.push(Arc::new(line));
        }
        self.older_loading = false;
        self.cleared.extend(gone);
        let excess = self.cleared.len().saturating_sub(KEEP);
        self.cleared.drain(..excess);
        self.reset_list();
        self.paused = false;
        self.unseen = 0;
        if !self.cleared.is_empty() {
            self.push(ChatLine {
                restore: Some(self.cleared.len()),
                ..ChatLine::notice("")
            });
        }
        self.push(ChatLine::event(
            tx!("chat_cleared", "Chat was cleared"),
            "trash-2",
            &[],
        ));
    }

    /// Puts the cleared lines back above what came since.
    fn restore_cleared(&mut self, cx: &mut Context<Self>) {
        let mut all: Vec<Arc<ChatLine>> = std::mem::take(&mut self.cleared);
        all.extend(self.lines.drain(..).filter(|l| l.restore.is_none()));
        let excess = all.len().saturating_sub(KEEP);
        all.drain(..excess);
        self.lines = all.into();
        self.reset_list();
        self.paused = false;
        self.unseen = 0;
        cx.notify();
    }

    /// Forgets the cleared lines (and the row offering them).
    fn dismiss_restore(&mut self, cx: &mut Context<Self>) {
        self.cleared.clear();
        self.sync_list();
        while let Some(ix) = self.lines.iter().position(|l| l.restore.is_some()) {
            self.lines.remove(ix);
            self.list.splice(ix..ix + 1, 0);
            self.list_known -= 1;
        }
        cx.notify();
    }

    /// The notices for a room update's changed modes: slow mode with its length, and the others on or off.
    fn announce_room_change(&mut self, before: &ChatroomInfo) {
        let on = |v: Option<bool>| v == Some(true);
        let room = self.room.clone();
        if on(before.slow_mode) != on(room.slow_mode)
            || (on(room.slow_mode) && before.message_interval != room.message_interval)
        {
            self.announce_mode(ChatMode::Slow, on(room.slow_mode), None, true);
        }
        for (mode, was, now) in [
            (
                ChatMode::Subscribers,
                before.subscribers_mode,
                room.subscribers_mode,
            ),
            (
                ChatMode::Followers,
                before.followers_mode,
                room.followers_mode,
            ),
            (ChatMode::Emotes, before.emotes_mode, room.emotes_mode),
        ] {
            if on(was) != on(now) {
                self.announce_mode(mode, on(now), None, true);
            }
        }
    }

    /// A chat mode turned on or off ("by <moderator>" when known). The room update and the mode's own event often
    /// both come: the second names the moderator on the first one's line instead of adding one.
    fn announce_mode(&mut self, mode: ChatMode, enabled: bool, by: Option<String>, changed: bool) {
        self.mode_notices
            .retain(|(_, _, at, _)| at.elapsed() < Duration::from_secs(5));
        let recent = self
            .mode_notices
            .iter()
            .find(|(m, e, _, _)| *m == mode && *e == enabled)
            .map(|n| n.3);
        if recent.is_some() && by.is_none() {
            return;
        }
        if recent.is_none() && !changed {
            return;
        }
        let interval = self.room.message_interval.filter(|i| *i > 0);
        let text: SharedString = match (mode, enabled, by.as_deref()) {
            (ChatMode::Slow, true, Some(by)) => match interval {
                Some(i) => txf!(
                    "chat_status_slow_mode_on_by_duration",
                    "Slow mode activated by %1$s (%2$s)",
                    by,
                    span(i)
                ),
                None => txf!(
                    "chat_status_slow_mode_on_by",
                    "Slow mode activated by %1$s.",
                    by
                ),
            },
            (ChatMode::Slow, true, None) => match interval {
                Some(i) => txf!(
                    "chat_status_slow_mode_on_duration",
                    "Slow mode activated. (%1$s)",
                    span(i)
                ),
                None => tx!("chat_status_slow_mode_on", "Slow mode activated"),
            },
            (ChatMode::Slow, false, Some(by)) => txf!(
                "chat_status_slow_mode_off_by",
                "Slow mode deactivated by %1$s",
                by
            ),
            (ChatMode::Slow, false, None) => {
                tx!("chat_status_slow_mode_off", "Slow mode deactivated")
            }
            (ChatMode::Subscribers, true, Some(by)) => txf!(
                "chat_status_subscribers_mode_on_by",
                "Subscribers-only mode activated by %1$s",
                by
            ),
            (ChatMode::Subscribers, true, None) => tx!(
                "chat_status_subscribers_mode_on",
                "Subscribers-only mode activated"
            ),
            (ChatMode::Subscribers, false, Some(by)) => {
                txf!(
                    "chat_status_subscribers_mode_off_by",
                    "Subscribers-only mode deactivated by %1$s",
                    by
                )
            }
            (ChatMode::Subscribers, false, None) => tx!(
                "chat_status_subscribers_mode_off",
                "Subscribers-only mode deactivated"
            ),
            (ChatMode::Followers, true, Some(by)) => txf!(
                "chat_status_followers_mode_on_by",
                "Followers-only mode activated by %1$s",
                by
            ),
            (ChatMode::Followers, true, None) => tx!(
                "chat_status_followers_mode_on",
                "Followers-only mode activated"
            ),
            (ChatMode::Followers, false, Some(by)) => txf!(
                "chat_status_followers_mode_off_by",
                "Followers-only mode deactivated by %1$s",
                by
            ),
            (ChatMode::Followers, false, None) => tx!(
                "chat_status_followers_mode_off",
                "Followers-only mode deactivated"
            ),
            (ChatMode::Emotes, true, Some(by)) => txf!(
                "chat_status_emotes_mode_on_by",
                "Emotes-only mode activated by %1$s",
                by
            ),
            (ChatMode::Emotes, true, None) => {
                tx!("chat_status_emotes_mode_on", "Emotes-only mode activated")
            }
            (ChatMode::Emotes, false, Some(by)) => txf!(
                "chat_status_emotes_mode_off_by",
                "Emotes-only mode deactivated by %1$s",
                by
            ),
            (ChatMode::Emotes, false, None) => tx!(
                "chat_status_emotes_mode_off",
                "Emotes-only mode deactivated"
            ),
        };
        let names: Vec<String> = by.into_iter().collect();
        if let Some(seq) = recent {
            self.edit_lines(
                |l| l.seq == seq,
                |l| {
                    l.plain = text.clone();
                    l.parts = vec![ContentPart::Text(text.to_string())];
                    l.event_names = names.clone();
                },
            );
            self.mode_notices.retain(|n| n.3 != seq);
            return;
        }
        let icon = match mode {
            ChatMode::Slow => "timer",
            ChatMode::Subscribers => "star",
            ChatMode::Followers => "heart",
            ChatMode::Emotes => "smile",
        };
        let name_refs: Vec<&str> = names.iter().map(String::as_str).collect();
        self.push(ChatLine::event(text, icon, &name_refs));
        if names.is_empty() {
            // Waiting a moment for the mode's own event to name who did it.
            self.mode_notices
                .push((mode, enabled, Instant::now(), self.seq));
        }
    }

    /// A message mentioning the user arrived: the inbox, and an alert when in the background.
    fn on_mention(&mut self, line: &ChatLine) {
        let Some(slug) = self.slug() else { return };
        state::add_mention(
            &slug,
            state::SavedMention {
                name: line.name.to_string(),
                color: line.color.clone(),
                text: line.plain.to_string(),
                ms: line.ms,
                id: line.id.clone(),
                slug: line.slug.clone(),
                sender_id: line.sender_id,
                content: line.content.clone(),
            },
        );
        if self.sheet != Some(Sheet::Mentions) {
            self.unread_mentions += 1;
        }
        let prefs = settings::get().chat;
        if (prefs.mention_toast || prefs.mention_sound) && !notify::app_focused() {
            if self
                .last_toast
                .is_some_and(|t| t.elapsed() < Duration::from_secs(3))
            {
                return;
            }
            self.last_toast = Some(Instant::now());
            if prefs.mention_toast {
                // A reply to you says so, with what you wrote (as received here, not as the replier quoted it).
                let original = line
                    .reply_to_me
                    .as_ref()
                    .map(|c| c.to_string())
                    .filter(|c| !c.trim().is_empty());
                match original {
                    Some(original) => notify::toast_lines(
                        &txf!("notif_reply_title", "%1$s replied to you", line.name),
                        &[
                            &line.plain,
                            &txf!("notif_reply_original", "↩ You: %1$s", original),
                        ],
                    ),
                    None => notify::toast(
                        &txf!(
                            "chat_mention_toast",
                            "%1$s mentioned you in %2$s's chat",
                            line.name,
                            slug
                        ),
                        &line.plain,
                    ),
                }
            }
            if prefs.mention_sound {
                notify::beep();
            }
        }
    }

    /// Fetches the history again and slots in what came while disconnected.
    fn load_missed(&mut self, cx: &mut Context<Self>) {
        let (Some(since), Some(channel_id)) = (self.missed_since, self.channel_id) else {
            return;
        };
        self.loading_missed = true;
        self.act(
            async move { rt::api().chat_history(channel_id, None).await },
            move |panel, result, _| {
                panel.loading_missed = false;
                panel.missed_since = None;
                match result {
                    Ok(history) => {
                        let known: HashSet<String> =
                            panel.lines.iter().map(|l| l.id.clone()).collect();
                        let mut missed: Vec<ChatLine> = history
                            .messages()
                            .iter()
                            .filter(|m| {
                                !known.contains(&m.id)
                                    && m.created_at_ms().is_some_and(|t| t >= since - 5_000)
                            })
                            .map(ChatLine::from_message)
                            .collect();
                        panel.settle_replies(&mut missed);
                        let n = missed.len();
                        for line in missed.iter_mut() {
                            panel.seq += 1;
                            line.seq = panel.seq;
                        }
                        for line in &missed {
                            panel.track(line);
                        }
                        let mut all: Vec<Arc<ChatLine>> = panel.lines.drain(..).collect();
                        all.extend(missed.into_iter().map(Arc::new));
                        // Keep everything before the gap in place; order the rest by time.
                        let first_after =
                            all.iter().position(|l| l.ms >= since).unwrap_or(all.len());
                        all[first_after..].sort_by_key(|l| l.ms);
                        panel.lines = all.into();
                        while panel.lines.len() > KEEP {
                            panel.lines.pop_front();
                        }
                        panel.reset_list();
                        panel.paused = false;
                        panel.flash(
                            if n == 0 {
                                tx!("chat_missed_none", "Nothing was missed")
                            } else {
                                txf!("chat_missed_loaded", "Loaded %d missed messages", n)
                            },
                            false,
                        );
                    }
                    Err(e) => panel.flash(e, true),
                }
            },
            cx,
        );
    }

    // ---- actions ----

    fn jump_to_bottom(&mut self, cx: &mut Context<Self>) {
        self.reset_list();
        self.paused = false;
        self.unseen = 0;
        cx.notify();
    }

    fn insert_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.to_string();
        self.input.update(cx, |input, cx| {
            input.insert(text, window, cx);
            input.focus(window, cx);
        });
        // The box's own insert says nothing: the send button lights up here.
        cx.notify();
    }

    fn start_reply_to(&mut self, line: &ChatLine, window: &mut Window, cx: &mut Context<Self>) {
        if line.notice || line.id.is_empty() {
            return;
        }
        self.reply = Some(ReplyTarget {
            message_id: line.id.clone(),
            content: line.content.clone(),
            sender_id: line.sender_id,
            sender_username: line.name.to_string(),
        });
        self.sheet = None;
        self.input.update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    fn copy_line(&mut self, line: &ChatLine, cx: &mut Context<Self>) {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(line.plain.to_string()));
        self.flash(tx!("chat_copied", "Copied"), false);
        cx.notify();
    }

    /// Seconds left before slow mode lets the user send again.
    fn slow_wait(&self) -> Option<u64> {
        if self.room.slow_mode != Some(true) || self.can_moderate() {
            return None;
        }
        let interval = self.room.message_interval.filter(|i| *i > 0)? as u64;
        let since = self.last_sent?.elapsed().as_secs();
        (since < interval).then(|| interval - since)
    }

    /// The user's own timeout or ban, while it lasts.
    fn active_ban(&mut self) -> Option<MyBan> {
        if let Some(ban) = &self.my_ban {
            if !ban.permanent && ban.until_ms.is_some_and(|t| t <= now_ms()) {
                self.my_ban = None;
            }
        }
        self.my_ban.clone()
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sending {
            return;
        }
        let text = self.input.read(cx).value().trim().to_string();
        if text.is_empty() {
            return;
        }
        if !session::signed_in() {
            go(&self.root, Route::Login, cx);
            return;
        }
        if text.starts_with('/') {
            self.remember_sent(&text);
            self.input
                .update(cx, |input, cx| input.set_value("", window, cx));
            self.run_command(&text, window, cx);
            cx.notify();
            return;
        }
        let Some(chatroom) = self.target.as_ref().map(|t| t.chatroom_id) else {
            return;
        };
        // Typed (and picked) emote names go out as emotes (the length is the typed one, as counted under the box).
        let typed = text.clone();
        let typed_len = text.chars().count();
        let text = composer::tag_emotes(&text, &self.emote_names());
        let blocked = if self.rules.is_some() && !self.rules_agreed {
            Some(tx!("chat_err_rules", "Agree to the chat rules first."))
        } else if self.active_ban().is_some() {
            Some(tx!("chat_err_banned", "You can't chat here right now."))
        } else if let Some(e) = self.mode_block().filter(|_| !self.celebrating) {
            Some(e)
        } else if let Some(wait) = self.slow_wait() {
            Some(txf!("chat_err_slow", "Slow mode: wait %ds.", wait))
        } else if typed_len > MAX_LEN {
            Some(txf!(
                "chat_err_length",
                "Messages can be at most %d characters.",
                MAX_LEN
            ))
        } else {
            None
        };
        if let Some(e) = blocked {
            self.send_error = Some(e);
            cx.notify();
            return;
        }
        self.remember_sent(&typed);
        if self.celebrating {
            self.send_celebration(chatroom, text, window, cx);
            return;
        }
        // Optimistic: the message shows at once as "sending", is confirmed when Kick echoes it, and offers a retry
        // if it fails.
        let reply = self.reply.take();
        self.send_error = None;
        self.input
            .update(cx, |input, cx| input.set_value("", window, cx));
        let message_ref = now_ms().to_string();
        let me = session::user().map(|u| u.id).unwrap_or(0);
        let look = self
            .lines
            .iter()
            .rev()
            .find(|l| me != 0 && l.sender_id == me && l.status == SendStatus::Sent && !l.notice)
            .cloned()
            // None of yours in the chat yet: your chat identity here (else the first one would go out plain).
            .or_else(|| self.own_look.clone());
        let line = ChatLine::local(&text, &message_ref, reply.as_ref(), look.as_deref());
        self.last_sent = Some(Instant::now());
        // The newest lines are where it shows.
        self.jump_to_bottom(cx);
        self.push(line);
        self.send_local(chatroom, text, reply, message_ref, cx);
        cx.notify();
    }

    /// Your chat identity in this channel (name colour, the badges you show), as a line to copy the look from.
    fn load_own_look(&mut self, cx: &mut Context<Self>) {
        self.own_look = None;
        let (Some(channel_id), Some(user)) = (self.channel_id, session::user()) else {
            return;
        };
        let generation = self.generation;
        self.act(
            async move { rt::api().chat_identity(channel_id, user.id).await },
            move |panel, result, _| {
                let Ok(mut identity) = result else { return };
                if panel.generation != generation {
                    return;
                }
                // As a message carries them: the badges shown.
                identity.badges.retain(|b| b.active);
                let sender = kciktv_core::models::ChatSender {
                    id: Some(user.id),
                    username: Some(user.username.clone()),
                    slug: Some(user.slug.clone()).filter(|s| !s.is_empty()),
                    // The identity endpoint's own type: the same fields as a message's sender.
                    identity: serde_json::to_value(&identity)
                        .ok()
                        .and_then(|v| serde_json::from_value(v).ok()),
                    ..Default::default()
                };
                let message = ChatMessage {
                    sender: Some(sender),
                    ..Default::default()
                };
                panel.own_look = Some(Arc::new(ChatLine::from_message(&message)));
            },
            cx,
        );
    }

    fn open_sheet(&mut self, sheet: Sheet, cx: &mut Context<Self>) {
        // One thing open at a time: a sheet takes an extension's place.
        self.close_ext_panel();
        if self.sheet != Some(sheet) {
            self.sheet_seq += 1;
        }
        self.sheet = Some(sheet);
        self.closing_drawer = None;
        match sheet {
            Sheet::Mentions => self.unread_mentions = 0,
            Sheet::Mod => self.load_stream_info(cx),
            Sheet::Bans => self.load_bans(cx),
            Sheet::ModLog => self.load_modlog(cx),
            Sheet::Activity => self.load_activity(cx),
            Sheet::Rewards => self.load_rewards(cx),
            Sheet::Queue => self.load_queue(cx),
            Sheet::Gifts => self.load_gifts(cx),
            Sheet::Identity => self.load_identity(cx),
            Sheet::BannedWords => self.load_banned_words(cx),
            Sheet::AiModeration => self.load_moderation_rules(cx),
            Sheet::Raid => {
                self.extras.tools.raid_pick = None;
                self.load_raid_list(cx)
            }
            Sheet::Goals => self.load_goals(cx),
            _ => {}
        }
        cx.notify();
    }

    fn toggle_sheet(&mut self, sheet: Sheet, cx: &mut Context<Self>) {
        if self.sheet == Some(sheet) {
            self.close_sheet(cx)
        } else {
            self.open_sheet(sheet, cx)
        }
    }

    fn close_sheet(&mut self, cx: &mut Context<Self>) {
        // A drawer sinks back into the composer the way it rose (drawn a moment longer, shrinking).
        if let Some(sheet) = self.sheet.filter(|s| s.is_drawer()) {
            self.sheet_seq += 1;
            let seq = self.sheet_seq;
            self.closing_drawer = Some((sheet, seq));
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(DRAWER_CLOSE_MS + 20))
                    .await;
                let _ = this.update(cx, |panel, cx| {
                    if panel.closing_drawer.is_some_and(|(_, s)| s == seq) {
                        panel.closing_drawer = None;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        self.sheet = None;
        self.cancel_confirm();
        self.reward_pick = None;
        self.gift_pick = None;
        cx.notify();
    }

    // ---- drawing ----

    fn header(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let active = self.sheet;
        let head_button = |id: &'static str, icon: &'static str, tip: SharedString, on: bool| {
            head_button(id, icon, tip, on)
        };
        let mut right = div().flex().flex_none().items_center().gap(px(2.));
        // The Chats page (a messenger's conversation): no mod view, mod tools or extensions there.
        let full = !self.bubbles;
        if full && self.can_moderate() {
            // Kick's mod view: the widgets around the chat, or back to the watch page.
            let tip = if self.mod_view {
                tx!("mod_view_exit", "Leave mod view")
            } else {
                tx!("mod_view", "Mod view")
            };
            right = right.child(
                head_button("chat-mod-view", "layout-dashboard", tip, self.mod_view).on_click(
                    cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(ChatPanelEvent::ToggleModView)),
                ),
            );
            if !self.mod_view {
                right = right.child(
                    head_button(
                        "chat-mod",
                        "shield",
                        tx!("chat_tip_mod", "Moderation"),
                        active == Some(Sheet::Mod),
                    )
                    .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                        panel.toggle_sheet(Sheet::Mod, cx)
                    })),
                );
            }
        }
        if full {
            for button in self.ext_button_elements(cx) {
                right = right.child(button);
            }
        }
        let unread = self.unread_mentions;
        right = right
            .child(
                div()
                    .relative()
                    .child(
                        head_button(
                            "chat-mentions",
                            "at-sign",
                            tx!("chat_tip_mentions", "Mentions"),
                            active == Some(Sheet::Mentions),
                        )
                        .on_click(cx.listener(
                            |panel, _: &ClickEvent, _, cx| panel.toggle_sheet(Sheet::Mentions, cx),
                        )),
                    )
                    .when(unread > 0, |d| {
                        d.child(
                            div()
                                .absolute()
                                .top(px(-2.))
                                .right(px(-2.))
                                .min_w(px(15.))
                                .h(px(15.))
                                .px(px(3.))
                                .rounded_full()
                                .bg(gpui::rgb(MENTION))
                                .text_color(theme::on_accent())
                                .text_size(px(10.))
                                .font_weight(FontWeight::BOLD)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(SharedString::from(unread.min(99).to_string())),
                        )
                    }),
            )
            .child(
                head_button(
                    "chat-users",
                    "users",
                    tx!("chat_tip_users", "Active chatters"),
                    active == Some(Sheet::Chatters),
                )
                .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                    panel.toggle_sheet(Sheet::Chatters, cx)
                })),
            )
            .when(full, |d| {
                d.child(
                    // ⋯: a small menu of everything else (mentions, rules, rewards, mod tools, chat settings).
                    self.more_menu(cx),
                )
            });
        // A slim bar of flat buttons: the hidden pinned message / poll / prediction on the left, the chat's own on the right.
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .h(px(44.))
            .px(px(6.))
            .border_b_1()
            .border_color(theme::edge())
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(2.))
                    .children(self.live_restore_buttons(cx)),
            )
            .child(right)
    }

    /// Connection trouble, a reconnect, and the missed-messages offer.
    fn status_bar(&mut self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(theme::S2))
            .mx(px(theme::S2))
            .mt(px(theme::S2))
            .px(px(theme::S3))
            .py(px(6.))
            .rounded_full()
            .bg(theme::glass_fill())
            .border_1()
            .border_color(theme::edge())
            .text_xs();
        if let Some(status) = self.status.clone() {
            let connecting = !self.connected_once && !self.gave_up;
            let tint = if connecting {
                theme::warning()
            } else {
                theme::danger()
            };
            let mut bar = bar
                .child(if connecting {
                    ui::spinner("chat-status-spin", 14.).into_any_element()
                } else {
                    ui::icon("wifi-off", 14.)
                        .text_color(tint)
                        .into_any_element()
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(theme::muted())
                        .child(status),
                );
            if self.gave_up {
                bar = bar.child(
                    widgets::ghost_button(
                        "chat-reconnect",
                        Some("refresh-cw"),
                        tx!("chat_reconnect", "Reconnect"),
                    )
                    .h(px(26.))
                    .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                        if let Some(client) = &panel.client {
                            client.manual_reconnect();
                        }
                        panel.gave_up = false;
                        panel.status = Some(tx!("chat_connecting", "Connecting to chat…"));
                        cx.notify();
                    })),
                );
            }
            return Some(bar);
        }
        if self.missed_since.is_some() {
            let load = if self.loading_missed {
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(ui::spinner("chat-missed-spin", 14.))
                    .child(tx!("chat_loading", "Loading…"))
                    .into_any_element()
            } else {
                widgets::ghost_button(
                    "chat-missed",
                    Some("history"),
                    tx!("chat_load_missed", "Load missed messages"),
                )
                .h(px(26.))
                .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| panel.load_missed(cx)))
                .into_any_element()
            };
            return Some(
                bar.child(ui::icon("circle-check", 14.).text_color(theme::accent()))
                    .child(
                        div()
                            .flex_1()
                            .text_color(theme::muted())
                            .child(tx!("chat_reconnected", "Reconnected")),
                    )
                    .child(load)
                    .child(
                        div()
                            .id("chat-missed-x")
                            .cursor_pointer()
                            .child(ui::icon("x", 14.).text_color(theme::dim()))
                            .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                                panel.missed_since = None;
                                cx.notify();
                            })),
                    ),
            );
        }
        None
    }

    /// The last short note as a toast: a glass pill over the top of the chat, or over the bottom of an open sheet.
    pub(super) fn flash_bar(&self, bottom: bool) -> Option<gpui::AnyElement> {
        use gpui::AnimationExt as _;
        let (text, error, _) = self.flash.as_ref()?;
        let tint = if *error {
            theme::danger()
        } else {
            theme::accent()
        };
        let icon = if *error {
            "circle-alert"
        } else {
            "circle-check"
        };
        let pill = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(12.))
            .py(px(7.))
            .rounded_full()
            .backdrop_blur(px(16.))
            .bg(gpui::linear_gradient(
                180.,
                gpui::linear_color_stop(theme::alpha(0x262626, 0.88), 0.),
                gpui::linear_color_stop(theme::alpha(0x1a1a1a, 0.84), 1.),
            ))
            .border_1()
            .border_color(gpui::Rgba { a: 0.4, ..tint })
            .shadow(vec![gpui::BoxShadow {
                color: theme::alpha(0x000000, 0.45),
                offset: gpui::point(px(0.), px(6.)),
                blur_radius: px(18.),
                spread_radius: px(-4.),
            }])
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .min_w_0()
            .max_w_full()
            .child(ui::icon(icon, 14.).flex_none().text_color(tint))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .whitespace_normal()
                    .child(text.clone()),
            )
            .with_animation(
                ("chat-flash", text.len() * 2 + *error as usize),
                gpui::Animation::new(Duration::from_millis(150))
                    .with_easing(gpui::ease_out_quint()),
                |this, delta| this.opacity(delta).mt(px((delta - 1.) * 4.)),
            );
        Some(
            div()
                .absolute()
                .map(|d| {
                    if bottom {
                        d.bottom(px(12.))
                    } else {
                        d.top(px(10.))
                    }
                })
                .left_0()
                .right_0()
                // The pill sizes to its text; only a long one wraps, inside this inset.
                .px(px(theme::S3))
                .flex()
                .justify_center()
                .child(pill)
                .into_any_element(),
        )
    }

    /// Opens a chat link: in the app for Kick pages, else in the browser (asking first unless trusted).
    fn open_link(&mut self, url: &str, cx: &mut Context<Self>) {
        // One reading of the link, the browser's: what is routed and trusted is exactly what opens.
        let Some(url) = crate::ui::link_prompt::web_url(url) else {
            return;
        };
        if let Some(route) = links::kick_route(&url) {
            go(&self.root, route, cx);
            return;
        }
        if settings::get().chat.trusts(&links::host(&url)) {
            cx.open_url(&url);
        } else {
            // The window's prompt (over the page, not squeezed into the chat), with "always trust" for its site.
            crate::ui::link_prompt::ask_from_chat(&url, cx);
        }
    }

    /// The pinned message as the live strip shows it, with the unpin button for mods.
    fn pinned_card(&mut self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let pin = self.pinned.clone()?;
        let expanded = self.pinned_expanded;
        // Smaller than the chat's lines: it sits over them.
        let pin_size = (self.view.size * 0.86).round().max(11.);
        let pin_emote = (self.view.emote_h * 0.72).round();
        // Who pinned it and when.
        let mut meta: Vec<SharedString> = Vec::new();
        if let Some(by) = self.pinned_by.as_ref() {
            meta.push(crate::system::i18n::tf("pinned_by_format", &[by]));
        }
        if let Some(at) = self.pinned_at {
            let date = format!("{} {}", line::local_date(at), line::local_time(at, false));
            meta.push(crate::system::i18n::tf("date_format_label", &[&date]));
        }
        let meta_line = meta
            .iter()
            .map(|m| m.as_ref())
            .collect::<Vec<&str>>()
            .join(" · ");
        let mut card = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .w_full()
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(theme::S1))
                    .w_full()
                    .child(
                        // A click shows the whole message (or folds it again).
                        div()
                            .id("pin-body")
                            .flex_1()
                            .min_w_0()
                            .cursor_pointer()
                            .when(!expanded, |d| {
                                d.max_h(px(pin_size * 1.5 * 2.)).overflow_hidden()
                            })
                            .child(self.line_body_at(&pin, pin_size, pin_emote, false, cx))
                            .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                                panel.pinned_expanded = !panel.pinned_expanded;
                                cx.notify();
                            })),
                    )
                    .child(
                        small_glass_button(
                            "pin-expand",
                            // Folds and unfolds the text (not the same arrow as hiding the strip above it).
                            if expanded { "minimize-2" } else { "maximize-2" },
                            if expanded {
                                tx!("chat_pin_less", "Show less")
                            } else {
                                tx!("chat_pin_more", "Show all")
                            },
                        )
                        .on_click(cx.listener(
                            |panel, _: &ClickEvent, _, cx| {
                                panel.pinned_expanded = !panel.pinned_expanded;
                                cx.notify();
                            },
                        )),
                    )
                    .when(self.view.can_mod, |d| {
                        d.child(
                            glass_button(
                                "pin-remove",
                                "pin-off",
                                tx!("chat_unpin", "Unpin"),
                                self.unpin_confirm,
                            )
                            .size(px(20.))
                            .on_click(cx.listener(
                                |panel, _: &ClickEvent, _, cx| {
                                    panel.unpin_confirm = !panel.unpin_confirm;
                                    cx.notify();
                                },
                            )),
                        )
                    }),
            )
            // Who pinned it and when: unfolded only (folded, it's the message's two lines).
            .when(expanded && !meta_line.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .text_xs()
                        .text_color(theme::dim())
                        .child(ui::icon("pin", 11.).text_color(theme::dim()))
                        .child(div().flex_1().min_w_0().truncate().child(meta_line)),
                )
            });
        // Unpinning asks first.
        if self.unpin_confirm && self.view.can_mod {
            card = card.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .mt(px(2.))
                    .p(px(theme::S2))
                    .rounded(px(theme::R_SM))
                    .bg(theme::alpha(0xff4d4f, 0.08))
                    .border_1()
                    .border_color(theme::alpha(0xff4d4f, 0.3))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t("unpin_title")),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::muted())
                            .child(t("unpin_message")),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(6.))
                            .child(
                                widgets::ghost_button("pin-cancel", None, t("cancel"))
                                    .h(px(26.))
                                    .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                                        panel.unpin_confirm = false;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                div()
                                    .id("pin-confirm")
                                    .flex()
                                    .items_center()
                                    .gap(px(5.))
                                    .h(px(26.))
                                    .px(px(10.))
                                    .rounded(px(theme::R_SM))
                                    .cursor_pointer()
                                    .bg(theme::danger())
                                    .text_color(gpui::rgb(0xffffff))
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .hover(|s| s.opacity(0.9))
                                    .child(ui::icon("pin-off", 12.).text_color(gpui::rgb(0xffffff)))
                                    .child(t("remove"))
                                    .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                                        panel.unpin_confirm = false;
                                        panel.unpin(cx);
                                    })),
                            ),
                    ),
            );
        }
        Some(card)
    }

    /// Skeleton chat lines while the history loads.
    fn skeleton_lines(&self) -> gpui::Div {
        let widths = [0.82, 0.55, 0.7, 0.4, 0.9, 0.62, 0.48, 0.76, 0.58, 0.68];
        let mut col = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .px(px(theme::S3))
            .py(px(theme::S3));
        for (i, w) in widths.iter().enumerate() {
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(ui::skeleton(("chat-sk-badge", i), px(16.), px(16.), 4.))
                    .child(ui::skeleton(
                        ("chat-sk-name", i),
                        px(56. + (i % 3) as f32 * 14.),
                        px(12.),
                        4.,
                    ))
                    .child(div().flex_1().child(ui::skeleton(
                        ("chat-sk-text", i),
                        gpui::relative(*w),
                        px(12.),
                        4.,
                    ))),
            );
        }
        col
    }

    /// Reads what drawing needs from the settings and session, only when either changed.
    fn refresh_view(&mut self) {
        let read = (settings::generation(), session::epoch());
        if read == self.view_read {
            self.view.can_mod = self.can_moderate();
            self.view.mod_quick = self.mod_view && self.view.can_mod;
            self.view.layout_key.0 =
                layout_size(settings::get().chat_font_size, self.view.mod_quick);
            return;
        }
        self.view_read = read;
        let s = settings::get();
        let c = &s.chat;
        let me = session::user();
        self.view = View {
            size: s.chat_font_size,
            timestamps: s.chat_timestamps,
            seconds: c.timestamp_seconds,
            emote_h: s.chat_font_size * 2. * c.emote_scale,
            animated: c.animated_emotes,
            badges_animated: c.subscriber_badges_animated,
            floating: c.floating_emotes,
            animation: c.animation,
            combos: c.emote_combos,
            quick_emotes: c.quick_emotes,
            quick_animated: c.quick_emotes_animated,
            emote_fps: c.emote_fps,
            nick: c.nick_detection,
            pinned_gifts: c.show_pinned_gifts,
            mod_channels: c.mod_emote_channels.clone(),
            layout_key: (
                layout_size(s.chat_font_size, self.mod_view && self.can_moderate()),
                s.chat_timestamps,
                c.timestamp_seconds,
                (c.emote_scale * 100.) as u32,
            ),
            hl_own: c.highlight_own,
            hl_mention: c.highlight_mentions,
            hl_mods: c.highlight_mods,
            hl_vips: c.highlight_vips,
            hl_ogs: c.highlight_ogs,
            hl_name: c.highlight_name_color,
            hl_fill: c.highlight_fill,
            me: me.as_ref().map(|u| u.id).unwrap_or(0),
            signed_in: session::signed_in(),
            can_mod: self.can_moderate(),
            mod_quick: self.mod_view && self.can_moderate(),
        };
        // New lines glide the list up together (one motion however many come), with the animations on.
        self.list
            .set_smooth_appends(self.view.animation != settings::EntryAnimation::None);

    }
}

impl Drop for ChatPanel {
    fn drop(&mut self) {
        self.disconnect();
    }
}

/// The chat's next frame for its own animation, marked `anim_only` so the mod view's widgets and docked sheet skip it.
pub(super) fn request_anim_frame(
    me: &gpui::WeakEntity<ChatPanel>,
    pending: &std::rc::Rc<std::cell::Cell<bool>>,
    window: &Window,
) {
    if pending.replace(true) {
        return;
    }
    let (me, pending) = (me.clone(), pending.clone());
    window.on_animation_frame(move |_, cx| {
        pending.set(false);
        let _ = me.update(cx, |panel, cx| {
            panel.anim_only.set(true);
            cx.notify();
            // The observers run before this: the next change is a real one again.
            let me = cx.weak_entity();
            cx.defer(move |cx| drop(me.update(cx, |panel, _| panel.anim_only.set(false))));
        });
    });
}

impl gpui::Render for ChatPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _p = crate::system::profile::span("chat");
        self.last_draw = Instant::now();
        self.deferred = false;
        LAST_DRAWN
            .with_borrow_mut(|l| l.insert(window.window_handle().window_id(), cx.entity_id()));
        self.anim_ms = self.anim_start.elapsed().as_millis() as u64;
        self.moving.set(false);
        self.refresh_view();
        self.sync_list();
        // The mod emote channels changed in the settings: their emotes again.
        if self.can_moderate()
            && self
                .mod_emotes_for
                .as_ref()
                .is_some_and(|(_, list)| *list != self.view.mod_channels)
        {
            self.load_mod_emotes(cx);
        }
        if self.view.layout_key != self.layout_key {
            self.layout_key = self.view.layout_key;
            self.reset_list();
            self.paused = false;
            self.unseen = 0;
        }
        if self.lang_generation != crate::system::i18n::generation() {
            self.lang_generation = crate::system::i18n::generation();
            self.set_placeholders(window, cx);
        }
        for (input, value) in std::mem::take(&mut self.pending_inputs) {
            input.update(cx, |i, cx| i.set_value(value, window, cx));
        }
        if self.session_epoch != session::epoch() && self.target.is_some() {
            // Signed in or out (or switched account): the standing belongs to someone else now.
            self.me = None;
            self.set_celebration(None);
            self.my_ban = None;
            self.points = None;
            self.kicks = None;
            self.identity = Load::Idle;
            if let (Some(client), Some(user)) = (&self.client, session::user()) {
                client.subscribe_to_channel_points(user.id);
            }
            self.load_standing(cx);
        }

        // One glass panel, no blur: nothing moves under it and the video's redraws reuse it (a cached view). The
        // Chats page draws it flat, square and edge to edge.
        let card = if self.bubbles {
            div().relative()
        } else {
            theme::glass_card_r(theme::R_PANEL)
        };
        let mut panel = card
            .flex()
            .flex_col()
            .flex_none()
            // The watch page sizes it (the width the user dragged).
            .w_full()
            .h_full()
            .child(self.header(cx));
        if let Some(bar) = self.status_bar(cx) {
            panel = panel.child(bar);
        }
        // A sheet gets the whole height; the gift strip comes back when it closes.
        if !self.sheet_inside() && self.view.pinned_gifts {
            if let Some(strip) = self.gift_strip() {
                panel = panel.child(strip);
            }
        }
        if !self.sheet_inside() {
            if let Some(board) = self.leaderboard_panel(cx) {
                panel = panel.child(board);
            }
        }

        if self.find.open {
            panel = panel.child(self.find_bar(cx));
        }
        self.side_room = window.viewport_size().width >= px(860.);
        let side = self.card_side();
        let mut body = div()
            .relative()
            .flex_1()
            .min_h_0()
            .when(side, |d| d.min_w_0())
            .when(!side, |d| d.mt(px(4.)));
        // A sheet covers the list: drawing it underneath would only cost (moving emotes most).
        if self.find.showing() && !self.sheet_covers() {
            body = body.child(self.find_results(cx));
        } else if !self.sheet_covers() {
            body = body.child(
                list(
                    self.list.clone(),
                    cx.processor(|panel, ix: usize, window, cx| panel.render_line(ix, window, cx)),
                )
                .size_full()
                // A messenger's conversation: room under the last bubble.
                .when(self.bubbles, |l| l.pb(px(12.))),
            );
        }
        if self.lines.is_empty() && self.target.is_some() {
            body = body.child(div().absolute().top_0().left_0().right_0().child(
                if self.history_loading {
                    self.skeleton_lines().into_any_element()
                } else {
                    widgets::state(
                        "message-square",
                        theme::muted(),
                        tx!("chat_waiting", "Waiting for messages…"),
                        None,
                        None,
                    )
                    .into_any_element()
                },
            ));
        }
        // Floating emotes rise over the messages; an emote combo shows over their bottom.
        if !self.sheet_covers() {
            if self.view.floating {
                body = body.child(self.floating_layer());
            }
            if let Some(pill) = self.combo_pill(cx) {
                body = body.child(pill);
            }
        }
        // The pinned message, the poll and the prediction: one frosted strip over the top of the list.
        if !self.sheet_inside() {
            if let Some(strip) = self.live_strip(cx) {
                body = body.child(strip);
            }
        }
        // A short note ("Copied", an error): a toast floating over the top of the chat (and the strip), moving nothing.
        if let Some(toast) = self.flash_bar(false).filter(|_| !self.sheet_has_flash()) {
            body = body.child(toast);
        }
        if self.paused && !self.find.showing() {
            let label: SharedString = if self.unseen > 0 {
                txf!("chat_new_messages", "%d new messages", self.unseen)
            } else {
                tx!("chat_paused", "Chat paused")
            };
            body =
                body.child(
                    div()
                        .absolute()
                        .bottom(px(10.))
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .child(widgets::pop_in(
                            "chat-resume-pop",
                            widgets::primary_button_icon("chat-resume", Some("arrow-down"), label)
                                .h(px(30.))
                                .rounded_full()
                                .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                                    panel.jump_to_bottom(cx)
                                })),
                        )),
                );
        }
        // The settings drawer goes under the list (which stays in sight); other sheets over it.
        let mut drawer = None;
        let mut beside = None;
        // A drawer just closed is drawn while it sinks away (unless another drawer took its place).
        let closing = self
            .closing_drawer
            .filter(|_| !self.sheet.is_some_and(|s| s.is_drawer()))
            .map(|(s, _)| s);
        if let Some(sheet) = self
            .sheet
            .filter(|s| !self.docked || s.is_drawer())
            .or(closing)
        {
            let element = self.render_sheet(sheet, window, cx);
            if sheet.is_drawer() {
                drawer = Some(element);
            } else if side {
                beside = Some(element);
            } else {
                body = body.child(element);
            }
        }
        panel = match beside {
            // The user card beside the conversation, which narrows (stays in sight).
            Some(card) => panel.child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .mt(px(4.))
                    .child(body)
                    .child(card),
            ),
            None => panel.child(body),
        };
        if let Some(drawer) = drawer {
            panel = panel.child(drawer);
        }
        panel
            .track_focus(&self.focus)
            // A click in the chat gives it the keyboard (for Ctrl+F), unless something in it took it (the
            // message field).
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|panel, _: &gpui::MouseDownEvent, window, cx| {
                    if !panel.focus.contains_focused(window, cx) {
                        window.focus(&panel.focus);
                    }
                }),
            )
            .children(self.emote_dock(cx).map(|dock| {
                div()
                    .flex_none()
                    .w_full()
                    .px(px(8.))
                    .pt(px(8.))
                    .border_t_1()
                    .border_color(theme::edge())
                    .child(dock)
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .w_full()
                    .border_t_1()
                    .border_color(theme::edge())
                    .child(self.composer(cx)),
            )
            .children(self.ext_popover(cx))
    }
}

thread_local! {
    /// Each window's chat panel drawn last (the one Ctrl+F finds in when nothing holds the keyboard).
    static LAST_DRAWN: std::cell::RefCell<std::collections::HashMap<gpui::WindowId, gpui::EntityId>> =
        Default::default();
}

// ---- glass pieces of the panel ----

/// A round glass icon button (the header's, the cards'): a faint disc that lights up on hover, green while `on`.
pub(crate) fn glass_button(
    id: impl Into<gpui::ElementId>,
    icon: &str,
    tip: SharedString,
    on: bool,
) -> gpui::Stateful<gpui::Div> {
    glass_button_sized(id, icon, tip, on, 32., 16.)
}

/// A small round button on a card's edge (20 px, its icon 12 px so it doesn't crowd the circle).
pub(crate) fn small_glass_button(
    id: impl Into<gpui::ElementId>,
    icon: &str,
    tip: SharedString,
) -> gpui::Stateful<gpui::Div> {
    glass_button_sized(id, icon, tip, false, 20., 12.)
}

fn glass_button_sized(
    id: impl Into<gpui::ElementId>,
    icon: &str,
    tip: SharedString,
    on: bool,
    size: f32,
    icon_size: f32,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(size))
        .rounded_full()
        .border_1()
        .cursor_pointer()
        .when(on, |d| {
            d.bg(theme::selected())
                .border_color(theme::alpha(theme::accent_hex(), 0.4))
        })
        .when(!on, |d| {
            d.bg(theme::sheen(0.04)).border_color(theme::edge())
        })
        .hover(|s| {
            s.bg(theme::glass_fill_hover())
                .border_color(theme::edge_strong())
        })
        .active(|s| s.bg(theme::pressed()))
        .child(ui::icon(icon, icon_size).text_color(if on {
            theme::accent()
        } else {
            theme::muted()
        }))
        .tooltip(move |window, cx| {
            gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
        })
}

/// A flat icon button of the chat's header: a soft fill on hover, green while `on` (its sheet is open).
fn head_button(
    id: impl Into<gpui::ElementId>,
    icon: &str,
    tip: SharedString,
    on: bool,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(30.))
        .rounded(px(theme::R_SM))
        .cursor_pointer()
        .when(on, |d| d.bg(theme::selected()))
        .hover(|s| s.bg(theme::hover()))
        .active(|s| s.bg(theme::pressed()))
        .child(ui::icon(icon, 16.).text_color(if on { theme::accent() } else { theme::muted() }))
        .tooltip(move |window, cx| {
            gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
        })
}

/// A soft glass fill tinted by `color` (0xRRGGBB): brighter at the top.
pub(crate) fn tinted_fill(color: u32) -> gpui::Background {
    gpui::linear_gradient(
        180.,
        gpui::linear_color_stop(theme::alpha(color, 0.15), 0.),
        gpui::linear_color_stop(theme::alpha(color, 0.05), 1.),
    )
}

/// The liquid top rim of a tinted card, in its colour.
pub(crate) fn tint_rim(radius: f32, color: u32) -> gpui::Div {
    let inset = (radius * 0.7).max(4.);
    div()
        .absolute()
        .top(px(-1.))
        .left(px(inset))
        .right(px(inset))
        .h(px(1.))
        .flex()
        .child(div().flex_1().h_full().bg(gpui::linear_gradient(
            90.,
            gpui::linear_color_stop(theme::alpha(color, 0.), 0.),
            gpui::linear_color_stop(theme::alpha(color, 0.7), 1.),
        )))
        .child(div().flex_1().h_full().bg(gpui::linear_gradient(
            90.,
            gpui::linear_color_stop(theme::alpha(color, 0.7), 0.),
            gpui::linear_color_stop(theme::alpha(color, 0.), 1.),
        )))
}

#[cfg(test)]
mod badge_tests {
    use super::{ShownBadge, shown_badges};

    fn sender(identity: serde_json::Value) -> kciktv_core::models::ChatSender {
        serde_json::from_value(serde_json::json!({ "id": 1, "username": "a", "identity": identity })).unwrap()
    }

    #[test]
    fn badges_are_picked_as_kick_com_picks_them() {
        let role = |k: &str, n: Option<i64>| ShownBadge::Role(k.into(), n);
        let global = |k: &str| ShownBadge::Global(k.into(), Some(format!("https://x/{k}.png").into()));
        let s = sender(serde_json::json!({
            "color": "#FFFFFF",
            "badges": [
                { "type": "moderator", "text": "Moderator" },
                { "type": "subscriber", "text": "Subscriber", "count": 7 },
                { "type": "og", "text": "OG" }
            ],
            "badges_v2": [
                { "name": "level", "image_url": "https://x/level.png", "selected": true, "sort_order": 2 },
                { "name": "hidden", "image_url": "https://x/hidden.png", "selected": false, "sort_order": 0 },
                { "name": "early", "image_url": "https://x/early.png", "sort_order": 1 }
            ]
        }));
        // Ordered ones first (by sort_order), the rest in their place (roles, then globals); four at most;
        // an unselected one never.
        assert_eq!(
            shown_badges(&s),
            vec![global("early"), global("level"), role("moderator", None), role("subscriber", Some(7))]
        );
    }
}

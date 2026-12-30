//! Typed realtime events ([`ChatEvent::parse`]) and emote tokenizing ([`tokenize_content`]).
//! Event names arrive namespaced (`App\Events\ChatMessageEvent`) or bare (`SlowModeActivated`);
//! unmodelled events and ones whose data doesn't decode come back as [`ChatEvent::Unknown`].

use super::Publication;
use crate::models::chat::{ChatMessage, ChatSender, PinnedMessage};
use crate::models::channel::ChatroomInfo;
use crate::models::de;
use crate::models::emote::emote_url;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub enum ChatEvent {
    /// `ChatMessageEvent` (only messages with an id and a sender, like the app).
    Message(ChatMessage),
    MessageDeleted(MessageDeleted),
    UserBanned(UserBanned),
    UserUnbanned(UserUnbanned),
    ChatroomClear(ChatroomClear),
    PinnedMessageCreated(PinnedMessage),
    PinnedMessageDeleted,
    /// A (re)subscription, with the month count (on `chatrooms.{id}.v2`).
    Subscription(Subscription),
    GiftedSubscriptions(GiftedSubscriptions),
    /// The channel went live (on `channel.{id}`).
    StreamerIsLive(StreamerIsLive),
    /// The stream ended (on `channel.{id}`).
    StopStreamBroadcast(StopStreamBroadcast),
    /// The chatroom's modes, all at once.
    ChatroomUpdated(ChatroomUpdated),
    /// `SlowModeActivated`, `FollowersModeDeactivated`, ...: one mode flipped.
    ChatModeChanged(ChatModeChanged),
    /// Another channel hosts this one.
    StreamHosted(StreamHosted),
    /// Title, category, language or tags changed (on `channel.{id}`, and with the id and
    /// viewer count on the private `livestream.{id}` channel).
    LivestreamUpdated(LivestreamUpdated),
    Unknown { event: String, data: String },
}

/// `App\Events\ChatMessageEvent` -> `ChatMessageEvent`.
pub fn short_event_name(event: &str) -> &str {
    event.rsplit(['\\', '.']).next().unwrap_or(event)
}

/// The events [`ChatEvent::parse`] reads into their own variant (a mode change aside); one of these coming back
/// as [`ChatEvent::Unknown`] had data that didn't decode.
pub const MODELLED_EVENTS: &[&str] = &[
    "ChatMessageEvent",
    "MessageDeletedEvent",
    "UserBannedEvent",
    "UserUnbannedEvent",
    "ChatroomClearEvent",
    "PinnedMessageCreatedEvent",
    "PinnedMessageDeletedEvent",
    "SubscriptionEvent",
    "GiftedSubscriptionsEvent",
    "StreamerIsLive",
    "StopStreamBroadcast",
    "ChatroomUpdatedEvent",
    "StreamHostedEvent",
    "LivestreamUpdated",
];

/// What Kick sends twice: `StreamHostEvent` (on `chatrooms.{id}.v2`, with less than `StreamHostedEvent`) and
/// `ChannelSubscriptionEvent` (on `channel.{id}`, with less than `SubscriptionEvent`).
pub const DUPLICATE_EVENTS: &[&str] = &["StreamHostEvent", "ChannelSubscriptionEvent"];

/// The short name an app handles `event` by (`App\Events\ChatMessageEvent` -> `ChatMessageEvent`), or none
/// for a duplicate or a modelled event whose data doesn't decode (a message without an id or sender, ...).
pub fn handled_event_name(event: &str, data: &str) -> Option<String> {
    let name = short_event_name(event);
    if name.is_empty() || DUPLICATE_EVENTS.contains(&name) {
        return None;
    }
    if MODELLED_EVENTS.contains(&name) && matches!(ChatEvent::parse(event, data), ChatEvent::Unknown { .. }) {
        log::debug!("dropped {name}: its data doesn't decode");
        return None;
    }
    Some(name.to_string())
}

fn decode<T: DeserializeOwned>(data: &str) -> Option<T> {
    // Some events send `[]` (or nothing) for "no data"; read those as `{}`.
    let value = match serde_json::from_str::<Value>(data) {
        Ok(v @ Value::Object(_)) => v,
        _ => Value::Object(Default::default()),
    };
    match serde_json::from_value(value) {
        Ok(t) => Some(t),
        Err(e) => {
            log::debug!("undecodable {}: {e}", std::any::type_name::<T>());
            None
        }
    }
}

impl ChatEvent {
    pub fn parse(event: &str, data: &str) -> ChatEvent {
        use ChatEvent as E;
        let name = short_event_name(event);
        let parsed = match name {
            "ChatMessageEvent" => decode::<ChatMessage>(data).filter(ChatMessage::is_displayable).map(E::Message),
            "MessageDeletedEvent" => decode(data).map(E::MessageDeleted),
            "UserBannedEvent" => decode(data).map(E::UserBanned),
            "UserUnbannedEvent" => decode(data).map(E::UserUnbanned),
            "ChatroomClearEvent" => decode(data).map(E::ChatroomClear),
            "PinnedMessageCreatedEvent" => {
                decode::<PinnedMessage>(data).filter(|p| p.message.as_ref().is_some_and(|m| m.sender.is_some())).map(E::PinnedMessageCreated)
            }
            "PinnedMessageDeletedEvent" => Some(E::PinnedMessageDeleted),
            "SubscriptionEvent" => decode::<Subscription>(data).filter(|s| !s.username.is_empty()).map(E::Subscription),
            "GiftedSubscriptionsEvent" => decode(data).map(E::GiftedSubscriptions),
            "StreamerIsLive" => decode(data).map(E::StreamerIsLive),
            "StopStreamBroadcast" => decode(data).map(E::StopStreamBroadcast),
            "ChatroomUpdatedEvent" => decode(data).map(E::ChatroomUpdated),
            "StreamHostedEvent" => decode::<StreamHosted>(data).filter(|h| h.host_username().is_some()).map(E::StreamHosted),
            "LivestreamUpdated" => decode(data).map(E::LivestreamUpdated),
            _ => ChatMode::from_event(name).and_then(|(mode, enabled)| {
                let raw: ChatModeEventData = decode(data)?;
                Some(E::ChatModeChanged(ChatModeChanged {
                    mode,
                    enabled,
                    message_interval: raw.message_interval.or(raw.slow_mode.and_then(|s| s.message_interval)),
                    by: raw.user,
                }))
            }),
        };
        parsed.unwrap_or_else(|| E::Unknown { event: event.to_string(), data: data.to_string() })
    }

    pub fn from_publication(p: &Publication) -> ChatEvent {
        ChatEvent::parse(p.event.as_deref().unwrap_or(""), p.data.as_deref().unwrap_or(""))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MessageDeleted {
    #[serde(deserialize_with = "de::opt_string")]
    pub id: Option<String>,
    #[serde(deserialize_with = "de::opt")]
    pub message: Option<MessageRef>,
    /// Removed by Kick's AI moderation.
    #[serde(rename = "aiModerated", deserialize_with = "de::bool")]
    pub ai_moderated: bool,
    #[serde(rename = "violatedRules", deserialize_with = "de::strings")]
    pub violated_rules: Vec<String>,
}

impl MessageDeleted {
    /// The deleted message's id.
    pub fn message_id(&self) -> Option<&str> {
        self.message.as_ref().and_then(|m| m.id.as_deref())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MessageRef {
    #[serde(deserialize_with = "de::opt_string")]
    pub id: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UserBanned {
    #[serde(deserialize_with = "de::opt_string")]
    pub id: Option<String>,
    #[serde(deserialize_with = "de::opt")]
    pub user: Option<ChatSender>,
    #[serde(deserialize_with = "de::opt")]
    pub banned_by: Option<ChatSender>,
    #[serde(deserialize_with = "de::bool")]
    pub permanent: bool,
    /// Timeout length, minutes.
    #[serde(deserialize_with = "de::opt_i64")]
    pub duration: Option<i64>,
    #[serde(deserialize_with = "de::opt_string")]
    pub expires_at: Option<String>,
}

impl UserBanned {
    pub fn username(&self) -> &str {
        self.user.as_ref().and_then(|u| u.username.as_deref()).unwrap_or("Unknown")
    }
    pub fn moderator(&self) -> &str {
        self.banned_by.as_ref().and_then(|u| u.username.as_deref()).unwrap_or("Moderator")
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UserUnbanned {
    #[serde(deserialize_with = "de::opt_string")]
    pub id: Option<String>,
    #[serde(deserialize_with = "de::opt")]
    pub user: Option<ChatSender>,
    #[serde(deserialize_with = "de::opt")]
    pub unbanned_by: Option<ChatSender>,
}

impl UserUnbanned {
    pub fn username(&self) -> &str {
        self.user.as_ref().and_then(|u| u.username.as_deref()).unwrap_or("Unknown")
    }
    pub fn moderator(&self) -> &str {
        self.unbanned_by.as_ref().and_then(|u| u.username.as_deref()).unwrap_or("Moderator")
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatroomClear {
    #[serde(deserialize_with = "de::opt_string")]
    pub id: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Subscription {
    #[serde(deserialize_with = "de::opt_i64")]
    pub chatroom_id: Option<i64>,
    #[serde(deserialize_with = "de::string")]
    pub username: String,
    /// 1 for a new sub (the app treats a missing count as 1).
    #[serde(deserialize_with = "de::opt_i64")]
    pub months: Option<i64>,
}

impl Subscription {
    pub fn months(&self) -> i64 {
        self.months.unwrap_or(1).max(1)
    }
    pub fn is_resub(&self) -> bool {
        self.months() > 1
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GiftedSubscriptions {
    #[serde(deserialize_with = "de::opt_i64")]
    pub chatroom_id: Option<i64>,
    #[serde(deserialize_with = "de::strings")]
    pub gifted_usernames: Vec<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub gifter_username: Option<String>,
    /// The gifter's all-time total in this channel.
    #[serde(deserialize_with = "de::opt_i64")]
    pub gifter_total: Option<i64>,
}

impl GiftedSubscriptions {
    pub fn gifter(&self) -> &str {
        self.gifter_username.as_deref().filter(|g| !g.is_empty()).unwrap_or("An Anonymous Gifter")
    }
    pub fn gifter_total(&self) -> i64 {
        self.gifter_total.unwrap_or(self.gifted_usernames.len() as i64)
    }
}

/// The `livestream` object of `StreamerIsLive` / `StopStreamBroadcast`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EventLivestream {
    #[serde(deserialize_with = "de::opt_i64")]
    pub id: Option<i64>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub channel_id: Option<i64>,
    #[serde(deserialize_with = "de::opt_string")]
    pub session_title: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub created_at: Option<String>,
    #[serde(deserialize_with = "de::opt")]
    pub channel: Option<EventChannel>,
}

impl EventLivestream {
    pub fn channel_id(&self) -> Option<i64> {
        self.channel_id.or(self.channel.as_ref().and_then(|c| c.id))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EventChannel {
    #[serde(deserialize_with = "de::opt_i64")]
    pub id: Option<i64>,
    #[serde(deserialize_with = "de::opt_bool")]
    pub is_banned: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StreamerIsLive {
    #[serde(deserialize_with = "de::opt")]
    pub livestream: Option<EventLivestream>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StopStreamBroadcast {
    #[serde(deserialize_with = "de::opt")]
    pub livestream: Option<EventLivestream>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatModeStatus {
    #[serde(deserialize_with = "de::bool")]
    pub enabled: bool,
    /// Slow mode, seconds.
    #[serde(deserialize_with = "de::opt_i64")]
    pub message_interval: Option<i64>,
    /// Followers mode, minutes.
    #[serde(deserialize_with = "de::opt_i64")]
    pub min_duration: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatroomUpdated {
    #[serde(deserialize_with = "de::opt_i64")]
    pub id: Option<i64>,
    #[serde(deserialize_with = "de::opt")]
    pub slow_mode: Option<ChatModeStatus>,
    #[serde(deserialize_with = "de::opt")]
    pub subscribers_mode: Option<ChatModeStatus>,
    #[serde(deserialize_with = "de::opt")]
    pub followers_mode: Option<ChatModeStatus>,
    #[serde(deserialize_with = "de::opt")]
    pub emotes_mode: Option<ChatModeStatus>,
}

impl ChatroomUpdated {
    /// Applies the modes this event carries to `room` (missing ones are kept), as the app's
    /// `handleChatroomUpdated` does. Returns whether anything changed.
    pub fn apply_to(&self, room: &mut ChatroomInfo) -> bool {
        let before = room.clone();
        if let Some(s) = &self.slow_mode {
            room.slow_mode = Some(s.enabled);
            room.message_interval = s.message_interval.or(room.message_interval);
        }
        if let Some(s) = &self.subscribers_mode {
            room.subscribers_mode = Some(s.enabled);
        }
        if let Some(s) = &self.followers_mode {
            room.followers_mode = Some(s.enabled);
            room.following_min_duration = s.min_duration.or(room.following_min_duration);
        }
        if let Some(s) = &self.emotes_mode {
            room.emotes_mode = Some(s.enabled);
        }
        *room != before
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatMode {
    Slow,
    Followers,
    Subscribers,
    Emotes,
}

impl ChatMode {
    /// `SlowModeActivated` -> `(Slow, true)`.
    fn from_event(name: &str) -> Option<(ChatMode, bool)> {
        let (mode, rest) = [
            ("SlowMode", ChatMode::Slow),
            ("FollowersMode", ChatMode::Followers),
            ("SubscribersMode", ChatMode::Subscribers),
            ("EmotesMode", ChatMode::Emotes),
        ]
        .into_iter()
        .find_map(|(prefix, mode)| name.strip_prefix(prefix).map(|rest| (mode, rest)))?;
        match rest {
            "Activated" => Some((mode, true)),
            "Deactivated" => Some((mode, false)),
            _ => None,
        }
    }
}

/// Raw data of the `*ModeActivated` / `*ModeDeactivated` events.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct ChatModeEventData {
    #[serde(deserialize_with = "de::opt")]
    user: Option<ChatSender>,
    #[serde(deserialize_with = "de::opt_i64")]
    message_interval: Option<i64>,
    #[serde(deserialize_with = "de::opt")]
    slow_mode: Option<ChatModeStatus>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChatModeChanged {
    pub mode: ChatMode,
    pub enabled: bool,
    /// The moderator who flipped it.
    pub by: Option<ChatSender>,
    /// Slow mode's interval in seconds, when the event has one.
    pub message_interval: Option<i64>,
}

impl ChatModeChanged {
    /// Applies the change to `room`; slow mode keeps the old interval when the event has
    /// none (or 0), as the app does. Returns whether anything changed.
    pub fn apply_to(&self, room: &mut ChatroomInfo) -> bool {
        let before = room.clone();
        match self.mode {
            ChatMode::Slow => {
                room.slow_mode = Some(self.enabled);
                if let Some(i) = self.message_interval.filter(|i| *i > 0) {
                    room.message_interval = Some(i);
                }
            }
            ChatMode::Followers => room.followers_mode = Some(self.enabled),
            ChatMode::Subscribers => room.subscribers_mode = Some(self.enabled),
            ChatMode::Emotes => room.emotes_mode = Some(self.enabled),
        }
        *room != before
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StreamHosted {
    #[serde(deserialize_with = "de::opt")]
    pub message: Option<HostMessage>,
    #[serde(deserialize_with = "de::opt")]
    pub user: Option<ChatSender>,
}

impl StreamHosted {
    pub fn host_username(&self) -> Option<&str> {
        self.user.as_ref().and_then(|u| u.username.as_deref()).filter(|u| !u.is_empty())
    }
    /// 0 when not given.
    pub fn viewers(&self) -> i64 {
        self.message.as_ref().and_then(|m| m.number_of_viewers).unwrap_or(0)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HostMessage {
    #[serde(deserialize_with = "de::opt_string")]
    pub id: Option<String>,
    #[serde(rename = "numberOfViewers", deserialize_with = "de::opt_i64")]
    pub number_of_viewers: Option<i64>,
    #[serde(rename = "optionalMessage", deserialize_with = "de::opt_string")]
    pub optional_message: Option<String>,
    #[serde(rename = "createdAt", deserialize_with = "de::opt_string")]
    pub created_at: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LivestreamUpdated {
    #[serde(deserialize_with = "de::opt")]
    pub livestream: Option<LivestreamUpdatedData>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LivestreamUpdatedData {
    #[serde(deserialize_with = "de::opt_i64")]
    pub id: Option<i64>,
    #[serde(deserialize_with = "de::opt_string")]
    pub session_title: Option<String>,
    #[serde(deserialize_with = "de::opt_bool")]
    pub is_live: Option<bool>,
    #[serde(deserialize_with = "de::opt_string")]
    pub language: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub lang_iso: Option<String>,
    #[serde(deserialize_with = "de::opt_bool")]
    pub is_mature: Option<bool>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub viewer_count: Option<i64>,
    #[serde(deserialize_with = "de::strings")]
    pub tags: Vec<String>,
    #[serde(deserialize_with = "de::vec")]
    pub categories: Vec<crate::models::common::CategoryInfo>,
}

/// A run of message text, or an emote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContentPart {
    Text(String),
    Emote { id: i64, name: String, url: String },
}

/// An `[emote:ID:NAME]` tag in a message: where it is (byte offsets of the whole tag) and what it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmoteTag<'a> {
    pub start: usize,
    pub end: usize,
    pub id: i64,
    pub name: &'a str,
}

/// The well-formed `[emote:ID:NAME]` tags in `content`, in order (the app's `\[emote:(\d+):([^\]]+)\]`).
pub fn emote_tags(content: &str) -> Vec<EmoteTag<'_>> {
    const OPEN: &str = "[emote:";
    let mut tags = Vec::new();
    let mut from = 0;
    while let Some(found) = content[from..].find(OPEN) {
        let start = from + found;
        let after = start + OPEN.len();
        match parse_emote_tag(&content[after..]) {
            Some((id, name, used)) => {
                tags.push(EmoteTag { start, end: after + used, id, name });
                from = after + used;
            }
            // Not a tag: look again after its `[`.
            None => from = start + 1,
        }
    }
    tags
}

/// Splits Kick's message text on `[emote:ID:NAME]` tags (the app's
/// `\[emote:(\d+):([^\]]+)\]`). Malformed tags stay text; adjacent text is merged.
pub fn tokenize_content(content: &str) -> Vec<ContentPart> {
    let mut parts = Vec::new();
    let mut last = 0;
    for tag in emote_tags(content) {
        if tag.start > last {
            parts.push(ContentPart::Text(content[last..tag.start].to_string()));
        }
        parts.push(ContentPart::Emote { id: tag.id, name: tag.name.to_string(), url: emote_url(tag.id) });
        last = tag.end;
    }
    if last < content.len() {
        parts.push(ContentPart::Text(content[last..].to_string()));
    }
    parts
}

/// `123:Name]...` -> (123, "Name", bytes consumed including `]`).
fn parse_emote_tag(s: &str) -> Option<(i64, &str, usize)> {
    let digits = s.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 || s.as_bytes().get(digits) != Some(&b':') {
        return None;
    }
    let id = s[..digits].parse().ok()?;
    let name_start = digits + 1;
    let close = s[name_start..].find(']')?;
    if close == 0 {
        return None;
    }
    Some((id, &s[name_start..name_start + close], name_start + close + 1))
}

/// The emote ids a message uses, in order, without repeats (to prefetch images).
pub fn emote_ids(content: &str) -> Vec<i64> {
    let mut ids = Vec::new();
    for part in tokenize_content(content) {
        if let ContentPart::Emote { id, .. } = part
            && !ids.contains(&id)
        {
            ids.push(id);
        }
    }
    ids
}

#[cfg(test)]
mod tests {
    use super::*;

    fn emote(id: i64, name: &str) -> ContentPart {
        ContentPart::Emote { id, name: name.into(), url: format!("https://files.kick.com/emotes/{id}/fullsize") }
    }

    #[test]
    fn tokenizes_emotes() {
        assert_eq!(tokenize_content(""), []);
        assert_eq!(tokenize_content("hi"), [ContentPart::Text("hi".into())]);
        assert_eq!(tokenize_content("[emote:37226:KEKW]"), [emote(37226, "KEKW")]);
        assert_eq!(
            tokenize_content("a [emote:1:x][emote:2:y z] b"),
            [ContentPart::Text("a ".into()), emote(1, "x"), emote(2, "y z"), ContentPart::Text(" b".into())]
        );
        // Malformed tags stay text, merged with their neighbours.
        assert_eq!(tokenize_content("[emote:x:y] [emote:1:] [emote:2:ok"), [ContentPart::Text("[emote:x:y] [emote:1:] [emote:2:ok".into())]);
        assert_eq!(tokenize_content("[[emote:5:a]]"), [ContentPart::Text("[".into()), emote(5, "a"), ContentPart::Text("]".into())]);
        assert_eq!(tokenize_content("ğü [emote:9:ş]"), [ContentPart::Text("ğü ".into()), emote(9, "ş")]);
        assert_eq!(emote_ids("[emote:1:a] [emote:2:b] [emote:1:a]"), [1, 2]);
    }

    #[test]
    fn handled_names_are_short_without_duplicates_or_broken_data() {
        assert_eq!(handled_event_name("App\\Events\\PollUpdateEvent", "{}").as_deref(), Some("PollUpdateEvent"));
        assert_eq!(handled_event_name("SlowModeActivated", "{}").as_deref(), Some("SlowModeActivated"));
        assert_eq!(handled_event_name("App\\Events\\StreamHostEvent", "{}"), None);
        assert_eq!(handled_event_name("ChannelSubscriptionEvent", "{}"), None);
        // A message without an id or sender is not shown.
        assert_eq!(handled_event_name("App\\Events\\ChatMessageEvent", r#"{"content":"hi"}"#), None);
        let message = r#"{"id":"m1","content":"hi","sender":{"id":1,"username":"a","slug":"a"}}"#;
        assert_eq!(handled_event_name("App\\Events\\ChatMessageEvent", message).as_deref(), Some("ChatMessageEvent"));
    }

    #[test]
    fn event_names() {
        assert_eq!(short_event_name("App\\Events\\ChatMessageEvent"), "ChatMessageEvent");
        assert_eq!(short_event_name("SlowModeActivated"), "SlowModeActivated");
        assert_eq!(ChatMode::from_event("FollowersModeDeactivated"), Some((ChatMode::Followers, false)));
        assert_eq!(ChatMode::from_event("SlowModeX"), None);
    }

    #[test]
    fn unknown_and_empty_data() {
        assert!(matches!(ChatEvent::parse("App\\Events\\PinnedMessageDeletedEvent", "[]"), ChatEvent::PinnedMessageDeleted));
        assert!(matches!(ChatEvent::parse("App\\Events\\PollUpdateEvent", "{}"), ChatEvent::Unknown { .. }));
        // A message without a sender is not shown.
        assert!(matches!(ChatEvent::parse("App\\Events\\ChatMessageEvent", r#"{"id":"1","content":"x"}"#), ChatEvent::Unknown { .. }));
        assert!(matches!(ChatEvent::parse("App\\Events\\ChatMessageEvent", "not json"), ChatEvent::Unknown { .. }));
    }

    #[test]
    fn mode_events_update_the_room() {
        let ev = ChatEvent::parse(
            "SlowModeActivated",
            r#"{"id":"x","user":{"id":1,"username":"mod"},"slow_mode":{"enabled":true,"message_interval":10}}"#,
        );
        let ChatEvent::ChatModeChanged(m) = ev else { panic!("{ev:?}") };
        assert_eq!((m.mode, m.enabled, m.message_interval), (ChatMode::Slow, true, Some(10)));
        assert_eq!(m.by.as_ref().and_then(|u| u.username.as_deref()), Some("mod"));
        let mut room = ChatroomInfo { message_interval: Some(5), ..Default::default() };
        assert!(m.apply_to(&mut room));
        assert_eq!((room.slow_mode, room.message_interval), (Some(true), Some(10)));

        let ev = ChatEvent::parse(
            "App\\Events\\ChatroomUpdatedEvent",
            r#"{"id":7,"slow_mode":{"enabled":false,"message_interval":3},"followers_mode":{"enabled":true,"min_duration":"60"},"emotes_mode":[]}"#,
        );
        let ChatEvent::ChatroomUpdated(u) = ev else { panic!("{ev:?}") };
        assert!(u.apply_to(&mut room));
        assert_eq!((room.slow_mode, room.message_interval), (Some(false), Some(3)));
        assert_eq!((room.followers_mode, room.following_min_duration, room.emotes_mode), (Some(true), Some(60), None));
        assert!(!u.apply_to(&mut room));
    }
}

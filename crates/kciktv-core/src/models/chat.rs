//! Chat messages from web.kick.com history, the live `ChatMessageEvent`, pins and the send reply.
//! History sends `chat_id` and `metadata` as a JSON *string*; the live event sends `chatroom_id` and an
//! object. Both decode into [`ChatMessage`].

use super::de;
use crate::chat::events::{ContentPart, tokenize_content};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatMessage {
    #[serde(deserialize_with = "de::string")]
    pub id: String,
    #[serde(alias = "chat_id", deserialize_with = "de::opt_i64")]
    pub chatroom_id: Option<i64>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub user_id: Option<i64>,
    /// Raw text with `[emote:ID:NAME]` tags; see [`ChatMessage::parts`].
    #[serde(deserialize_with = "de::string")]
    pub content: String,
    /// `message`, `reply`, `celebration`, `gift`, ...; see [`ChatMessage::kind`].
    #[serde(rename = "type", deserialize_with = "de::string")]
    pub message_type: String,
    /// `2026-12-25T02:11:14Z` (history) or with fractional seconds (live).
    #[serde(deserialize_with = "de::opt_string")]
    pub created_at: Option<String>,
    #[serde(deserialize_with = "de::opt")]
    pub sender: Option<ChatSender>,
    #[serde(deserialize_with = "de::json_or_string")]
    pub metadata: Option<MessageMetadata>,
    #[serde(deserialize_with = "de::opt_string")]
    pub thread_parent_id: Option<String>,
}

/// What a message is, as the app tells them apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageKind {
    Message,
    /// A reply; [`ChatMessage::reply`] has what it answers.
    Reply,
    /// A sub anniversary (`celebration`) or a gifted-sub line (`gifted_sub`/`sub_gift`).
    Celebration,
    /// A Kicks gift with a message (history only; live gifts are `KicksGifted` events).
    Gift,
    Other,
}

/// The message a reply answers.
#[derive(Debug, Clone, PartialEq)]
pub struct ReplyTo {
    pub message_id: Option<String>,
    /// Newlines collapsed, as shown.
    pub content: Option<String>,
    pub sender: Option<ChatSender>,
}

impl ChatMessage {
    /// Whether the app would show it: it needs an id and a sender.
    pub fn is_displayable(&self) -> bool {
        !self.id.is_empty() && self.sender.is_some()
    }
    pub fn kind(&self) -> MessageKind {
        match self.message_type.as_str() {
            "" | "message" => {
                if self.reply().is_some() {
                    MessageKind::Reply
                } else {
                    MessageKind::Message
                }
            }
            "reply" => MessageKind::Reply,
            "celebration" | "gifted_sub" | "sub_gift" => MessageKind::Celebration,
            "gift" => MessageKind::Gift,
            _ => MessageKind::Other,
        }
    }
    /// The content with runs of newlines turned into one space (chat is one line per message).
    pub fn display_content(&self) -> String {
        crate::format::collapse_newlines(&self.content)
    }
    /// The content split into text and emotes.
    pub fn parts(&self) -> Vec<ContentPart> {
        tokenize_content(&self.display_content())
    }
    pub fn created_at_ms(&self) -> Option<i64> {
        crate::format::parse_iso_millis(self.created_at.as_deref()?)
    }
    /// The client-side reference a sender attached (to match an optimistic local echo).
    pub fn message_ref(&self) -> Option<&str> {
        self.metadata.as_ref()?.message_ref.as_deref()
    }
    pub fn reply(&self) -> Option<ReplyTo> {
        let m = self.metadata.as_ref()?;
        if m.original_sender.is_none() && m.original_message.is_none() {
            return None;
        }
        Some(ReplyTo {
            message_id: m.original_message.as_ref().and_then(|o| o.id.clone()),
            content: m.original_message.as_ref().and_then(|o| o.content.as_deref()).map(crate::format::collapse_newlines),
            sender: m.original_sender.clone(),
        })
    }
    pub fn celebration(&self) -> Option<&Celebration> {
        self.metadata.as_ref()?.celebration.as_ref()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatSender {
    #[serde(deserialize_with = "de::opt_i64")]
    pub id: Option<i64>,
    #[serde(deserialize_with = "de::opt_string")]
    pub username: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub slug: Option<String>,
    #[serde(deserialize_with = "de::opt")]
    pub identity: Option<ChatIdentity>,
    /// Some events (gifts) carry the color here instead of in `identity`.
    #[serde(deserialize_with = "de::opt_string")]
    pub username_color: Option<String>,
    #[serde(alias = "profile_pic", deserialize_with = "de::opt_string")]
    pub profile_picture: Option<String>,
}

impl ChatSender {
    /// The name color (`#55FFC7`).
    pub fn color(&self) -> Option<&str> {
        self.identity.as_ref().and_then(|i| i.color.as_deref()).or(self.username_color.as_deref()).filter(|c| !c.is_empty())
    }
    pub fn badges(&self) -> &[ChatBadge] {
        self.identity.as_ref().map(|i| i.badges.as_slice()).unwrap_or_default()
    }
    pub fn badges_v2(&self) -> &[ChatBadgeV2] {
        self.identity.as_ref().map(|i| i.badges_v2.as_slice()).unwrap_or_default()
    }
    pub fn display_name(&self) -> &str {
        self.username.as_deref().unwrap_or("Unknown")
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatIdentity {
    #[serde(deserialize_with = "de::opt_string")]
    pub color: Option<String>,
    #[serde(deserialize_with = "de::vec")]
    pub badges: Vec<ChatBadge>,
    #[serde(deserialize_with = "de::vec")]
    pub badges_v2: Vec<ChatBadgeV2>,
}

/// A role badge (`broadcaster`, `moderator`, `vip`, ...); `count` is months for `subscriber`, gifts for `sub_gifter`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatBadge {
    #[serde(rename = "type", deserialize_with = "de::string")]
    pub badge_type: String,
    #[serde(deserialize_with = "de::opt_string")]
    pub text: Option<String>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub count: Option<i64>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub sort_order: Option<i64>,
}

/// An image badge (levels, collectibles), with its own image.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatBadgeV2 {
    #[serde(deserialize_with = "de::opt_string")]
    pub name: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub image_url: Option<String>,
    #[serde(deserialize_with = "de::opt_bool")]
    pub selected: Option<bool>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub sort_order: Option<i64>,
    /// `global`, `channel`, ...
    #[serde(deserialize_with = "de::opt_string")]
    pub badge_type: Option<String>,
    #[serde(deserialize_with = "de::opt")]
    pub metadata: Option<BadgeV2Metadata>,
}

/// The only place a chat payload exposes a viewer's level.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BadgeV2Metadata {
    #[serde(deserialize_with = "de::opt_i64")]
    pub level: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MessageMetadata {
    #[serde(deserialize_with = "de::opt_string")]
    pub message_ref: Option<String>,
    #[serde(deserialize_with = "de::opt")]
    pub original_sender: Option<ChatSender>,
    #[serde(deserialize_with = "de::opt")]
    pub original_message: Option<OriginalMessage>,
    #[serde(deserialize_with = "de::opt")]
    pub celebration: Option<Celebration>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OriginalMessage {
    #[serde(deserialize_with = "de::opt_string")]
    pub id: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub content: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Celebration {
    #[serde(deserialize_with = "de::opt_string")]
    pub id: Option<String>,
    #[serde(rename = "type", deserialize_with = "de::opt_string")]
    pub celebration_type: Option<String>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub total_months: Option<i64>,
    #[serde(deserialize_with = "de::opt_string")]
    pub created_at: Option<String>,
}

/// web.kick.com `api/v1/chat/{channelId}/history`: newest first, `cursor` pages back; older deployments are flat.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatHistoryResponse {
    #[serde(deserialize_with = "de::opt")]
    pub data: Option<ChatHistoryData>,
    #[serde(deserialize_with = "de::vec")]
    pub messages: Vec<ChatMessage>,
    #[serde(deserialize_with = "de::opt")]
    pub pinned_message: Option<PinnedMessage>,
    #[serde(alias = "nextCursor", deserialize_with = "de::opt_string")]
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatHistoryData {
    #[serde(deserialize_with = "de::opt_string")]
    pub cursor: Option<String>,
    #[serde(deserialize_with = "de::vec")]
    pub messages: Vec<ChatMessage>,
    #[serde(deserialize_with = "de::opt")]
    pub pinned_message: Option<PinnedMessage>,
}

impl ChatHistoryResponse {
    pub fn raw_messages(&self) -> &[ChatMessage] {
        match &self.data {
            Some(d) if !d.messages.is_empty() => &d.messages,
            _ => &self.messages,
        }
    }
    /// The displayable messages, oldest first (the API sends newest first).
    pub fn messages(&self) -> Vec<ChatMessage> {
        let mut out: Vec<ChatMessage> = self.raw_messages().iter().filter(|m| m.is_displayable()).cloned().collect();
        out.sort_by_key(|m| m.created_at_ms().unwrap_or(0));
        out
    }
    pub fn pinned_message(&self) -> Option<&PinnedMessage> {
        self.data.as_ref().and_then(|d| d.pinned_message.as_ref()).or(self.pinned_message.as_ref())
    }
    /// The cursor for the previous (older) page.
    pub fn cursor(&self) -> Option<&str> {
        self.data.as_ref().and_then(|d| d.cursor.as_deref()).or(self.cursor.as_deref()).filter(|c| !c.is_empty())
    }
}

/// A pinned message (history's `pinned_message`; `PinnedMessageCreatedEvent` spells it `pinnedBy`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PinnedMessage {
    #[serde(deserialize_with = "de::opt")]
    pub message: Option<ChatMessage>,
    #[serde(alias = "pinnedBy", deserialize_with = "de::opt")]
    pub pinned_by: Option<ChatSender>,
    /// Seconds; the event sends it as a string.
    #[serde(deserialize_with = "de::opt_i64")]
    pub duration: Option<i64>,
}

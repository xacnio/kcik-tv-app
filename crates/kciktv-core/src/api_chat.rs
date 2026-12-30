//! Chat features beyond reading and sending: moderation, polls, predictions, channel points,
//! Kicks gifts, user cards, chat identity and rules, mod log / activity feed. [`parse_extra`]
//! decodes the realtime events [`crate::chat::events`] leaves as `Unknown`.

use crate::api::KickApi;
use crate::endpoints::Endpoint;
use crate::error::{Error, Result};
use crate::models::chat::{ChatBadge, ChatBadgeV2, ChatHistoryResponse, ChatMessage, ChatSender};
use crate::models::de;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// `web.kick.com/api/v1/channels/{id}/chat/settings` → `data`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatSettings {
    #[serde(deserialize_with = "de::opt")]
    pub slow_mode: Option<ChatSetting>,
    #[serde(deserialize_with = "de::opt")]
    pub followers_only_mode: Option<ChatSetting>,
    #[serde(deserialize_with = "de::opt")]
    pub subscribers_only_mode: Option<ChatSetting>,
    #[serde(deserialize_with = "de::opt")]
    pub emotes_only_mode: Option<ChatSetting>,
    /// Accounts younger than `duration_seconds` can't chat.
    #[serde(deserialize_with = "de::opt")]
    pub minimum_account_age: Option<ChatSetting>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatSetting {
    #[serde(deserialize_with = "de::bool")]
    pub enabled: bool,
    #[serde(deserialize_with = "de::opt_i64")]
    pub duration_seconds: Option<i64>,
}

impl ChatSettings {
    /// Overwrites the room's modes with these (the ones present); true when anything changed.
    pub fn apply_to(&self, room: &mut crate::models::ChatroomInfo) -> bool {
        let before = room.clone();
        if let Some(s) = &self.slow_mode {
            room.slow_mode = Some(s.enabled);
            if let Some(d) = s.duration_seconds.filter(|d| *d > 0) {
                room.message_interval = Some(d);
            }
        }
        if let Some(f) = &self.followers_only_mode {
            room.followers_mode = Some(f.enabled);
            if let Some(d) = f.duration_seconds.filter(|d| *d >= 0) {
                room.following_min_duration = Some(d / 60);
            }
        }
        if let Some(s) = &self.subscribers_only_mode {
            room.subscribers_mode = Some(s.enabled);
        }
        if let Some(e) = &self.emotes_only_mode {
            room.emotes_mode = Some(e.enabled);
        }
        *room != before
    }
}

/// `web.kick.com/api/v1/channels/{id}/chat/moderation-rules` → `data`: the AI moderation's level per kind of
/// message. 0 lets it through; 1–3 filter more and more (hate speech is never below 1); gibberish and spam are
/// 0 or 1.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModerationRules {
    #[serde(deserialize_with = "de::i64")]
    pub sexual_content: i64,
    #[serde(deserialize_with = "de::i64")]
    pub hate_speech: i64,
    #[serde(deserialize_with = "de::i64")]
    pub violence: i64,
    #[serde(deserialize_with = "de::i64")]
    pub bullying: i64,
    #[serde(deserialize_with = "de::i64")]
    pub drugs: i64,
    #[serde(deserialize_with = "de::i64")]
    pub weapons: i64,
    #[serde(deserialize_with = "de::i64")]
    pub gibberish: i64,
    #[serde(deserialize_with = "de::i64")]
    pub spam: i64,
}

impl ModerationRules {
    /// Kick's profiles: unfiltered, minimal, moderate, maximum (as its dashboard sets them).
    pub const PROFILES: [ModerationRules; 4] = [
        ModerationRules { sexual_content: 0, hate_speech: 1, violence: 0, bullying: 0, drugs: 0, weapons: 0, gibberish: 0, spam: 0 },
        ModerationRules { sexual_content: 1, hate_speech: 1, violence: 1, bullying: 1, drugs: 1, weapons: 1, gibberish: 0, spam: 0 },
        ModerationRules { sexual_content: 2, hate_speech: 2, violence: 2, bullying: 2, drugs: 2, weapons: 2, gibberish: 0, spam: 0 },
        ModerationRules { sexual_content: 3, hate_speech: 3, violence: 3, bullying: 3, drugs: 3, weapons: 3, gibberish: 1, spam: 1 },
    ];

    /// The profile these rules are (None: custom).
    pub fn profile(&self) -> Option<usize> {
        Self::PROFILES.iter().position(|p| p == self)
    }
}

/// `api/v2/channels/{slug}/goals`: a follower, subscription or Kicks goal.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChannelGoal {
    #[serde(deserialize_with = "de::string")]
    pub id: String,
    /// `followers`, `subscriptions` or `kicks`.
    #[serde(rename = "type", deserialize_with = "de::string")]
    pub kind: String,
    #[serde(deserialize_with = "de::i64")]
    pub current_value: i64,
    #[serde(deserialize_with = "de::i64")]
    pub target_value: i64,
    #[serde(deserialize_with = "de::opt_string")]
    pub end_date: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub achieved_at: Option<String>,
    /// `active`, `achieved`, `expired` or `canceled`.
    #[serde(deserialize_with = "de::string")]
    pub status: String,
    #[serde(deserialize_with = "de::i64")]
    pub channel_id: i64,
    /// The emote at the tip of the progress bar.
    #[serde(deserialize_with = "de::opt_string")]
    pub progress_bar_emoji_id: Option<String>,
}

impl ChannelGoal {
    /// What's left to reach the target.
    pub fn remaining(&self) -> i64 {
        (self.target_value - self.current_value).max(0)
    }

    pub fn achieved(&self) -> bool {
        self.status == "achieved" || self.achieved_at.is_some() || (self.target_value > 0 && self.current_value >= self.target_value)
    }
}

/// An emote a goal's progress bar can show (`api/v2/channels/{slug}/emotes/goals`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GoalEmote {
    #[serde(deserialize_with = "de::string")]
    pub id: String,
    #[serde(deserialize_with = "de::string")]
    pub name: String,
}

/// `api/v2/channels/{slug}/me`: the signed-in user's standing in a channel.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChannelMe {
    #[serde(deserialize_with = "de::bool")]
    pub is_broadcaster: bool,
    #[serde(deserialize_with = "de::bool")]
    pub is_moderator: bool,
    #[serde(deserialize_with = "de::bool")]
    pub is_super_admin: bool,
    #[serde(deserialize_with = "de::bool")]
    pub is_following: bool,
    #[serde(deserialize_with = "de::opt_string")]
    pub following_since: Option<String>,
    /// Go-live notifications of the channel are on (followed channels).
    #[serde(alias = "livestream_notifications", deserialize_with = "de::bool")]
    pub has_notifications: bool,
    #[serde(deserialize_with = "de::opt")]
    pub banned: Option<MeBanned>,
    /// Present (an object) when subscribed.
    pub subscription: Option<Value>,
    /// Milestones waiting to be shared in chat (a subscription renewal…).
    #[serde(deserialize_with = "de::vec")]
    pub celebrations: Vec<Celebration>,
}

/// A milestone the user can share in chat once (`channel_me`'s `celebrations`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Celebration {
    #[serde(deserialize_with = "de::string")]
    pub id: String,
    /// `subscription_renewed`, …
    #[serde(rename = "type", deserialize_with = "de::string")]
    pub kind: String,
    #[serde(deserialize_with = "de::opt_string")]
    pub created_at: Option<String>,
    pub metadata: CelebrationMetadata,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CelebrationMetadata {
    #[serde(deserialize_with = "de::opt_i64")]
    pub total_months: Option<i64>,
}

impl ChannelMe {
    pub fn can_moderate(&self) -> bool {
        self.is_broadcaster || self.is_moderator || self.is_super_admin
    }
    pub fn is_subscribed(&self) -> bool {
        self.subscription.as_ref().is_some_and(|s| s.is_object())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MeBanned {
    #[serde(deserialize_with = "de::opt_string")]
    pub reason: Option<String>,
    #[serde(deserialize_with = "de::bool")]
    pub permanent: bool,
    #[serde(deserialize_with = "de::opt_string")]
    pub expires_at: Option<String>,
}

/// `api/v2/channels/{channel}/users/{user}`: the user card.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChannelUser {
    #[serde(deserialize_with = "de::opt_i64")]
    pub id: Option<i64>,
    #[serde(deserialize_with = "de::opt_string")]
    pub username: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub slug: Option<String>,
    #[serde(alias = "profilepic", deserialize_with = "de::opt_string")]
    pub profile_pic: Option<String>,
    #[serde(deserialize_with = "de::bool")]
    pub is_staff: bool,
    #[serde(deserialize_with = "de::bool")]
    pub is_channel_owner: bool,
    #[serde(deserialize_with = "de::bool")]
    pub is_moderator: bool,
    #[serde(deserialize_with = "de::vec")]
    pub badges: Vec<ChatBadge>,
    #[serde(deserialize_with = "de::opt_string")]
    pub following_since: Option<String>,
    /// When the account was made (joined Kick).
    #[serde(deserialize_with = "de::opt_string")]
    pub created_at: Option<String>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub subscribed_for: Option<i64>,
    pub banned: Option<Value>,
}

impl ChannelUser {
    pub fn is_banned(&self) -> bool {
        self.banned.as_ref().is_some_and(|b| b.is_object())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BanUser {
    #[serde(deserialize_with = "de::opt_i64")]
    pub id: Option<i64>,
    #[serde(deserialize_with = "de::opt_string")]
    pub username: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub profile_pic: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BanDetails {
    #[serde(deserialize_with = "de::opt_string")]
    pub reason: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub banned_at: Option<String>,
    #[serde(deserialize_with = "de::bool")]
    pub permanent: bool,
    #[serde(deserialize_with = "de::opt_string")]
    pub expires_at: Option<String>,
}

/// One entry of `api/v2/channels/{slug}/bans`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BanItem {
    #[serde(deserialize_with = "de::opt")]
    pub banned_user: Option<BanUser>,
    #[serde(deserialize_with = "de::opt")]
    pub banned_by: Option<BanUser>,
    #[serde(rename = "ban", deserialize_with = "de::opt")]
    pub details: Option<BanDetails>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct IdentityBadge {
    #[serde(rename = "type", deserialize_with = "de::string")]
    pub badge_type: String,
    #[serde(deserialize_with = "de::opt_string")]
    pub text: Option<String>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub count: Option<i64>,
    #[serde(deserialize_with = "de::bool")]
    pub active: bool,
    #[serde(deserialize_with = "de::opt_i64")]
    pub sort_order: Option<i64>,
}

/// The user's look in one channel: badges they own (with `active` = shown) and name colour.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatIdentity {
    #[serde(deserialize_with = "de::vec")]
    pub badges: Vec<IdentityBadge>,
    #[serde(deserialize_with = "de::vec")]
    pub badges_v2: Vec<ChatBadgeV2>,
    #[serde(deserialize_with = "de::opt_string")]
    pub color: Option<String>,
}

/// The name colours Kick offers (the app's `PROFILE_COLORS`).
pub const PROFILE_COLORS: [&str; 32] = [
    "#FFD899", "#FFC466", "#FF9D00", "#FBCFD8", "#F2708A", "#E9113C", "#DEB2FF", "#BC66FF", "#B9D6F6", "#72ACED", "#1475E1",
    "#BAFEA3", "#75FD46", "#93EBE0", "#31D6C2", "#00CCB3", "#00F1FF", "#4CFF75", "#55FFC7", "#6F87FF", "#AAA9FF", "#BDFF28",
    "#E26EFF", "#E4D88F", "#E5FFAB", "#FEA0CF", "#FF2C56", "#FF4117", "#FF55B3", "#FFA600", "#FFAE76", "#FFFFFF",
];

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PollOption {
    #[serde(deserialize_with = "de::i64")]
    pub id: i64,
    #[serde(deserialize_with = "de::string")]
    pub label: String,
    #[serde(deserialize_with = "de::i64")]
    pub votes: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Poll {
    #[serde(deserialize_with = "de::string")]
    pub title: String,
    #[serde(deserialize_with = "de::vec")]
    pub options: Vec<PollOption>,
    /// Seconds.
    #[serde(deserialize_with = "de::i64")]
    pub duration: i64,
    /// Seconds left when the event was sent.
    #[serde(deserialize_with = "de::i64")]
    pub remaining: i64,
    #[serde(deserialize_with = "de::i64")]
    pub result_display_duration: i64,
    #[serde(deserialize_with = "de::bool")]
    pub has_voted: bool,
    #[serde(deserialize_with = "de::opt_i64")]
    pub voted_option_id: Option<i64>,
}

impl Poll {
    pub fn total_votes(&self) -> i64 {
        self.options.iter().map(|o| o.votes).sum()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PredictionOutcome {
    #[serde(deserialize_with = "de::string")]
    pub id: String,
    #[serde(deserialize_with = "de::string")]
    pub title: String,
    #[serde(deserialize_with = "de::i64")]
    pub total_vote_amount: i64,
    #[serde(deserialize_with = "de::i64")]
    pub vote_count: i64,
    #[serde(deserialize_with = "de::opt_f64")]
    pub return_rate: Option<f64>,
    /// Who put the most points on it (Kick sends a few, the biggest first).
    #[serde(deserialize_with = "de::vec")]
    pub top_users: Vec<PredictionTopUser>,
}

/// One of an outcome's biggest bettors.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PredictionTopUser {
    #[serde(deserialize_with = "de::opt_i64")]
    pub user_id: Option<i64>,
    #[serde(deserialize_with = "de::string")]
    pub username: String,
    #[serde(deserialize_with = "de::i64")]
    pub amount: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PredictionVote {
    #[serde(deserialize_with = "de::opt_string")]
    pub outcome_id: Option<String>,
    #[serde(deserialize_with = "de::i64")]
    pub total_vote_amount: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prediction {
    #[serde(deserialize_with = "de::string")]
    pub id: String,
    #[serde(deserialize_with = "de::string")]
    pub title: String,
    /// `ACTIVE`, `LOCKED`, `RESOLVED`, `CANCELLED`.
    #[serde(deserialize_with = "de::string")]
    pub state: String,
    #[serde(deserialize_with = "de::vec")]
    pub outcomes: Vec<PredictionOutcome>,
    /// Seconds the voting stays open.
    #[serde(deserialize_with = "de::i64")]
    pub duration: i64,
    #[serde(deserialize_with = "de::opt_string")]
    pub created_at: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub winning_outcome_id: Option<String>,
    #[serde(deserialize_with = "de::opt")]
    pub user_vote: Option<PredictionVote>,
}

impl Prediction {
    pub fn is_active(&self) -> bool {
        self.state.eq_ignore_ascii_case("ACTIVE")
    }
    pub fn is_finished(&self) -> bool {
        self.state.eq_ignore_ascii_case("RESOLVED") || self.state.eq_ignore_ascii_case("CANCELLED")
    }
    pub fn total(&self) -> i64 {
        self.outcomes.iter().map(|o| o.total_vote_amount).sum()
    }
    /// When voting closes (ms), from `created_at` + `duration`.
    pub fn closes_at_ms(&self) -> Option<i64> {
        crate::format::parse_iso_millis(self.created_at.as_deref()?).map(|t| t + self.duration * 1000)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PredictionEvent {
    #[serde(deserialize_with = "de::opt")]
    pub prediction: Option<Prediction>,
    #[serde(deserialize_with = "de::opt")]
    pub user_vote: Option<PredictionVote>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reward {
    #[serde(deserialize_with = "de::string")]
    pub id: String,
    #[serde(deserialize_with = "de::string")]
    pub title: String,
    #[serde(deserialize_with = "de::i64")]
    pub cost: i64,
    #[serde(deserialize_with = "de::opt_string")]
    pub description: Option<String>,
    #[serde(deserialize_with = "de::bool")]
    pub is_enabled: bool,
    #[serde(deserialize_with = "de::bool")]
    pub is_paused: bool,
    #[serde(deserialize_with = "de::bool")]
    pub is_user_input_required: bool,
    #[serde(deserialize_with = "de::opt_string")]
    pub prompt: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub background_color: Option<String>,
    /// Redemptions of it are accepted at once (they never wait in the queue).
    #[serde(rename = "should_redemptions_skip_request_queue", deserialize_with = "de::bool")]
    pub skips_queue: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Redemption {
    #[serde(deserialize_with = "de::string")]
    pub id: String,
    #[serde(deserialize_with = "de::string")]
    pub reward_id: String,
    #[serde(deserialize_with = "de::opt_string")]
    pub reward_title: Option<String>,
    #[serde(deserialize_with = "de::string")]
    pub username: String,
    #[serde(rename = "username_color", deserialize_with = "de::opt_string")]
    pub user_color: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub user_input: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub status: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub created_at: Option<String>,
}

/// `RewardRedeemedEvent`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RewardRedeemed {
    #[serde(deserialize_with = "de::string")]
    pub reward_title: String,
    #[serde(deserialize_with = "de::string")]
    pub username: String,
    #[serde(deserialize_with = "de::opt_string")]
    pub user_input: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub reward_background_color: Option<String>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub reward_cost: Option<i64>,
}

/// `PointsUpdated` on `private-channelpoints-{user}`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PointsUpdated {
    #[serde(deserialize_with = "de::string")]
    pub reason: String,
    #[serde(deserialize_with = "de::i64")]
    pub points: i64,
    #[serde(deserialize_with = "de::i64")]
    pub balance: i64,
    #[serde(deserialize_with = "de::opt_i64")]
    pub channel_id: Option<i64>,
}

/// A Kicks gift, as the shop lists it and events carry it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Gift {
    #[serde(deserialize_with = "de::string")]
    pub gift_id: String,
    #[serde(deserialize_with = "de::string")]
    pub name: String,
    #[serde(deserialize_with = "de::i64")]
    pub amount: i64,
    #[serde(deserialize_with = "de::opt_string")]
    pub tier: Option<String>,
    #[serde(rename = "type", deserialize_with = "de::opt_string")]
    pub gift_type: Option<String>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub character_limit: Option<i64>,
    /// Seconds a gift stays pinned.
    #[serde(deserialize_with = "de::opt_i64")]
    pub pinned_time: Option<i64>,
}

impl Gift {
    pub fn image_url(&self) -> String {
        gift_image_url(&self.gift_id)
    }
}

pub fn gift_image_url(gift_id: &str) -> String {
    format!("https://files.kick.com/kicks/gifts/{}.webp", gift_id.replace('_', "-"))
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GiftSender {
    #[serde(deserialize_with = "de::opt_i64")]
    pub id: Option<i64>,
    #[serde(deserialize_with = "de::string")]
    pub username: String,
    #[serde(deserialize_with = "de::opt_string")]
    pub username_color: Option<String>,
    #[serde(alias = "profile_pic", deserialize_with = "de::opt_string")]
    pub profile_picture: Option<String>,
}

/// One row of a channel leaderboard: who, and how many subs gifted (or KICKs sent).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LeaderboardEntry {
    #[serde(deserialize_with = "de::opt_i64")]
    pub user_id: Option<i64>,
    #[serde(deserialize_with = "de::string")]
    pub username: String,
    #[serde(deserialize_with = "de::i64")]
    pub quantity: i64,
}

/// A channel leaderboard over three periods; a period the channel turned off is `None`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Leaderboard {
    pub week: Option<Vec<LeaderboardEntry>>,
    pub month: Option<Vec<LeaderboardEntry>>,
    pub lifetime: Option<Vec<LeaderboardEntry>>,
}

impl Leaderboard {
    /// Reads `{prefix}_week`, `{prefix}_month` and `{lifetime}` (each with its `_enabled` flag).
    fn from_json(v: &Value, lifetime: &str, prefix: &str) -> Self {
        let period = |key: &str| -> Option<Vec<LeaderboardEntry>> {
            let on = v.get(format!("{key}_enabled")).and_then(|e| e.as_bool()).unwrap_or(true);
            on.then(|| v.get(key).cloned().and_then(|r| serde_json::from_value(r).ok()).unwrap_or_default())
        };
        Leaderboard { week: period(&format!("{prefix}_week")), month: period(&format!("{prefix}_month")), lifetime: period(lifetime) }
    }

    /// Gifted subs (`channels/{slug}/leaderboards`).
    pub fn from_gifts(v: &Value) -> Self {
        Self::from_json(v, "gifts", "gifts")
    }

    /// KICKs sent (`kicks/{channelId}/leaderboard`, under `data`).
    pub fn from_kicks(v: &Value) -> Self {
        Self::from_json(v.get("data").unwrap_or(v), "kicks_gifts_lifetime", "kicks_gifts")
    }
}

/// A pinned gift (`kicks/{channel}/pinned-gifts`) and the live `KicksGifted` event.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GiftEvent {
    #[serde(deserialize_with = "de::opt_string")]
    pub gift_transaction_id: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub message: Option<String>,
    #[serde(deserialize_with = "de::opt")]
    pub sender: Option<GiftSender>,
    #[serde(deserialize_with = "de::opt")]
    pub gift: Option<Gift>,
    #[serde(deserialize_with = "de::opt_string")]
    pub created_at: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub expires_at: Option<String>,
}

/// Realtime events the core's [`crate::chat::ChatEvent`] doesn't model.
#[derive(Debug, Clone, PartialEq)]
pub enum ExtraEvent {
    PollUpdate(Poll),
    PollDelete,
    Prediction(PredictionEvent),
    RewardRedeemed(RewardRedeemed),
    PointsUpdated(PointsUpdated),
    KicksGifted(GiftEvent),
    /// A goal was created, moved, reached, changed or canceled (on `channel_{id}`): the goal as it is now.
    Goal(ChannelGoal),
}

fn decode<T: DeserializeOwned>(data: &str) -> Option<T> {
    let value = match serde_json::from_str::<Value>(data) {
        Ok(v @ Value::Object(_)) => v,
        _ => Value::Object(Default::default()),
    };
    serde_json::from_value(value).ok()
}

/// Decodes an event by name (`App\Events\PollUpdateEvent` or bare).
pub fn parse_extra(event: &str, data: &str) -> Option<ExtraEvent> {
    let name = crate::chat::events::short_event_name(event);
    Some(match name {
        "PollUpdateEvent" => {
            #[derive(Deserialize, Default)]
            #[serde(default)]
            struct W {
                #[serde(deserialize_with = "de::opt")]
                poll: Option<Poll>,
            }
            ExtraEvent::PollUpdate(decode::<W>(data)?.poll?)
        }
        "PollDeleteEvent" => ExtraEvent::PollDelete,
        "PredictionCreated" | "PredictionUpdated" => {
            let e: PredictionEvent = decode(data)?;
            e.prediction.as_ref()?;
            ExtraEvent::Prediction(e)
        }
        "RewardRedeemedEvent" => ExtraEvent::RewardRedeemed(decode(data)?),
        "PointsUpdated" => ExtraEvent::PointsUpdated(decode(data)?),
        "KicksGifted" => ExtraEvent::KicksGifted(decode(data)?),
        "GoalCreatedEvent" | "GoalUpdatedEvent" | "GoalProgressUpdateEvent" | "GoalAchievedEvent" | "GoalCanceledEvent" => {
            let v: Value = serde_json::from_str(data).ok()?;
            // The goal itself, or wrapped in `goal`.
            let goal: ChannelGoal = serde_json::from_value(v.get("goal").cloned().unwrap_or(v)).ok()?;
            if goal.id.is_empty() {
                return None;
            }
            ExtraEvent::Goal(goal)
        }
        _ => return None,
    })
}

/// A ULID-like id (Crockford base32: 10 time + 16 random chars), as Kick wants for redemptions.
pub fn transaction_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    const CHARS: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let mut out = String::with_capacity(26);
    let mut time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    let mut t = [0u8; 10];
    for c in t.iter_mut().rev() {
        *c = CHARS[(time % 32) as usize];
        time /= 32;
    }
    out.extend(t.iter().map(|&b| b as char));
    let mut seed = std::collections::hash_map::RandomState::new().build_hasher();
    seed.write_u64(time);
    let mut r = seed.finish();
    for i in 0..16 {
        if i == 8 {
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_u64(r);
            r = h.finish();
        }
        out.push(CHARS[(r % 32) as usize] as char);
        r /= 32;
    }
    out
}

/// One line of the mod log (`chatrooms/{id}/events`) or activity feed (`channels/{slug}/events`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FeedEntry {
    pub kind: String,
    pub text: String,
    pub created_at: Option<String>,
    /// The event's `event_data`, for callers that word it themselves.
    pub data: Value,
}

fn s<'a>(v: &'a Value, path: &str) -> Option<&'a str> {
    v.pointer(path).and_then(|x| x.as_str()).filter(|x| !x.is_empty())
}

/// Turns a raw mod-log / activity event into a readable line.
pub fn describe_feed_event(v: &Value) -> FeedEntry {
    let kind = s(v, "/event_type").unwrap_or("event").to_string();
    let d = v.get("event_data").cloned().unwrap_or(Value::Null);
    let user = s(&d, "/user/username").unwrap_or("Someone");
    let target = s(&d, "/banned/username").or(s(&d, "/user/username")).unwrap_or("someone");
    let k = kind.to_lowercase();
    let text = if k.contains("unban") {
        format!("{user} unbanned {target}")
    } else if k.contains("ban") || k.contains("timeout") {
        let duration = d.pointer("/ban/duration").and_then(|x| x.as_i64());
        let reason = s(&d, "/ban/reason").map(|r| format!(" ({r})")).unwrap_or_default();
        match duration {
            Some(m) if m > 0 => format!("{user} timed out {target} for {m} min{reason}"),
            _ => format!("{user} banned {target}{reason}"),
        }
    } else if k.contains("pin") {
        let content = s(&d, "/pinned_message/content").unwrap_or("");
        let by = s(&d, "/pinned_message/sender/username").unwrap_or("");
        if k.contains("unpin") || k.contains("delete") {
            format!("{user} unpinned a message")
        } else {
            format!("{user} pinned {by}: {content}")
        }
    } else if k.contains("category") {
        format!("{user} changed the category to {}", s(&d, "/category/name").unwrap_or("?"))
    } else if k.contains("follow") {
        format!("{user} followed")
    } else if k.contains("sub") {
        let total = d.pointer("/subscription/total").and_then(|x| x.as_i64()).unwrap_or(1);
        if total > 1 { format!("{user} subscribed ({total} months)") } else { format!("{user} subscribed") }
    } else if k.contains("reward") || k.contains("redemption") {
        let title = s(&d, "/reward/reward_title").unwrap_or("a reward");
        let input = s(&d, "/reward/user_input").map(|i| format!(": {i}")).unwrap_or_default();
        format!("{user} redeemed {title}{input}")
    } else if k.contains("host") || k.contains("raid") {
        format!("{user} hosted the channel")
    } else {
        format!("{user}: {}", kind.replace('_', " "))
    };
    let created_at = s(v, "/created_at").or(s(&d, "/created_at")).map(str::to_string);
    FeedEntry { kind, text, created_at, data: d }
}

/// Realtime events of the activity feed: `private-channel_{id}` (and `KicksGifted` on `channel_{id}`), named like
/// the REST feed's `event_type`.
pub const ACTIVITY_EVENTS: &[&str] = &[
    "FollowerAdded",
    "SubscriptionCreated",
    "SubscriptionRenewed",
    "SubscriptionGifted",
    "CelebrationConsumed",
    "HostReceived",
    "RedeemedReward",
    "FirstTimeChatter",
    "KicksGifted",
    "FollowersGoalCreated",
    "FollowersGoalCanceled",
    "FollowersGoalAchieved",
    "SubscriptionsGoalCreated",
    "SubscriptionsGoalCanceled",
    "SubscriptionsGoalAchieved",
    "KicksGoalCreated",
    "KicksGoalCanceled",
    "KicksGoalAchieved",
];

/// Realtime events of the mod log (`private-chatroom_{id}`), named like the REST log's `event_type`.
pub const MODLOG_EVENTS: &[&str] = &[
    "BannedWordAdded",
    "BannedWordDeleted",
    "BannedUserAdded",
    "BannedUserDeleted",
    "UserTimeouted",
    "SlowModeActivated",
    "SlowModeDeactivated",
    "EmotesModeActivated",
    "EmotesModeDeactivated",
    "FollowersModeActivated",
    "FollowersModeDeactivated",
    "SubscribersModeActivated",
    "SubscribersModeDeactivated",
    "MessagePinned",
    "MessageUnpinned",
    "MessageDeleted",
    "PollCreated",
    "PollDeleted",
    "MatureModeActivated",
    "MatureModeDeactivated",
    "AccountAgeModeActivated",
    "AccountAgeModeDeactivated",
    "UnbanRequestSubmitted",
    "UnbanRequestApproved",
    "UnbanRequestRejected",
];

/// A realtime activity / mod-log event as a feed entry (`modlog` says which list it belongs to), or `None` for
/// any other event. `created_at` is left empty when the event has none.
pub fn live_feed_entry(event: &str, data: &str) -> Option<(bool, FeedEntry)> {
    let name = crate::chat::events::short_event_name(event);
    let modlog = if MODLOG_EVENTS.contains(&name) {
        true
    } else if ACTIVITY_EVENTS.contains(&name) {
        false
    } else {
        return None;
    };
    let d: Value = serde_json::from_str(data).ok().filter(Value::is_object)?;
    Some((modlog, describe_feed_event(&serde_json::json!({ "event_type": name, "event_data": d }))))
}

/// Kick's error text from a failed write (`{"status":{"message":…}}` or `{"message":…}`).
pub fn error_text(status: u16, body: &str) -> String {
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| v.pointer("/status/message").or_else(|| v.get("message")).or_else(|| v.get("error")).and_then(|m| m.as_str()).map(str::to_string))
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| format!("HTTP {status}"))
}

impl KickApi {
    fn auth(&self) -> Result<String> {
        self.token().map(|t| format!("Bearer {t}")).ok_or_else(|| Error::Config("not signed in".into()))
    }

    async fn ok(&self, endpoint: Endpoint) -> Result<()> {
        let r = self.http().send(endpoint.request()).await?;
        if r.is_success() { Ok(()) } else { Err(Error::Other(error_text(r.status, &r.body))) }
    }

    async fn json<T: DeserializeOwned>(&self, endpoint: Endpoint) -> Result<T> {
        let r = self.http().send(endpoint.request()).await?;
        if !r.is_success() {
            return Err(Error::Status { status: r.status, body: r.body });
        }
        r.json()
    }

    /// `data` of a `{"data": …}` answer.
    async fn data<T: DeserializeOwned + Default>(&self, endpoint: Endpoint) -> Result<T> {
        let v: Value = self.json(endpoint).await?;
        Ok(v.get("data").cloned().and_then(|d| serde_json::from_value(d).ok()).unwrap_or_default())
    }

    pub async fn channel_me(&self, slug: &str) -> Result<ChannelMe> {
        self.json(Endpoint::GetChannelUserMe { slug: slug.into(), token: self.auth()? }).await
    }

    pub async fn channel_user(&self, channel_slug: &str, user_slug: &str) -> Result<ChannelUser> {
        self.json(Endpoint::GetChannelUserInfo {
            channel_slug: channel_slug.into(),
            user_slug: user_slug.into(),
            token: self.token().map(|t| format!("Bearer {t}")),
        })
        .await
    }

    /// A user's recent messages in a channel (needs a sign-in).
    pub async fn user_messages(&self, channel_id: i64, user_id: i64, channel_slug: &str) -> Result<ChatHistoryResponse> {
        self.user_messages_page(channel_id, user_id, channel_slug, None).await
    }

    /// A page of a user's messages in a channel; `cursor` (from the previous page's
    /// [`ChatHistoryResponse::cursor`]) goes further back.
    pub async fn user_messages_page(&self, channel_id: i64, user_id: i64, channel_slug: &str, cursor: Option<String>) -> Result<ChatHistoryResponse> {
        self.json(Endpoint::GetUserChatHistory {
            channel_id,
            user_id,
            token: self.auth()?,
            referer: format!("https://kick.com/{channel_slug}"),
            cursor,
        })
        .await
    }

    /// Acts on a celebration: `consume` shares it (with `message` as the chat line), `dismiss`
    /// drops it, `defer` keeps it for later.
    pub async fn celebration_action(&self, chatroom_id: i64, celebration_id: &str, action: &str, message: Option<&str>) -> Result<()> {
        let mut body = json!({ "action": action });
        if let Some(m) = message {
            body["message"] = json!(m);
        }
        self.ok(Endpoint::PostChannelCelebrationAction { chatroom_id, celebration_id: celebration_id.into(), token: self.auth()?, body: body.to_string() })
            .await
    }

    pub async fn delete_message(&self, chatroom_id: i64, message_id: &str) -> Result<()> {
        self.ok(Endpoint::DeleteMessage { chatroom_id, message_id: message_id.into(), token: self.auth()? }).await
    }

    pub async fn timeout_user(&self, slug: &str, username: &str, minutes: i64) -> Result<()> {
        let body = json!({ "banned_username": username, "duration": minutes, "permanent": false }).to_string();
        self.ok(Endpoint::TimeoutUser { slug: slug.into(), token: self.auth()?, body }).await
    }

    pub async fn ban_user(&self, slug: &str, username: &str, reason: Option<&str>) -> Result<()> {
        let mut body = json!({ "banned_username": username, "permanent": true });
        if let Some(r) = reason.filter(|r| !r.is_empty()) {
            body["reason"] = json!(r);
        }
        self.ok(Endpoint::BanUser { slug: slug.into(), token: self.auth()?, body: body.to_string() }).await
    }

    pub async fn unban_user(&self, slug: &str, username: &str) -> Result<()> {
        self.ok(Endpoint::UnbanUser { slug: slug.into(), username: username.into(), token: self.auth()? }).await
    }

    /// `api/internal/v1/user/moderators` as Kick sends it (crossban.rs reads the channels out of it).
    pub async fn user_moderators_raw(&self) -> Result<Value> {
        self.json(Endpoint::UserModerators { token: self.auth()? }).await
    }

    pub async fn bans(&self, slug: &str) -> Result<Vec<BanItem>> {
        self.json(Endpoint::GetBans { slug: slug.into(), token: self.auth()? }).await
    }

    /// Pins `message` (the message as Kick sent it) for `duration_secs`.
    pub async fn pin_message(&self, slug: &str, message: &ChatMessage, duration_secs: i64) -> Result<()> {
        let body = json!({ "message": message, "duration": duration_secs }).to_string();
        self.ok(Endpoint::PinMessage { slug: slug.into(), token: self.auth()?, body }).await
    }

    pub async fn unpin_message(&self, slug: &str) -> Result<()> {
        self.ok(Endpoint::UnpinMessage { slug: slug.into(), token: self.auth()? }).await
    }

    /// Changes chat modes: only the given fields (`slow_mode`, `message_interval`,
    /// `followers_mode`, `following_min_duration`, `subscribers_mode`, `emotes_mode`).
    pub async fn update_chatroom(&self, slug: &str, fields: Value) -> Result<()> {
        self.ok(Endpoint::UpdateChatroomSettings { slug: slug.into(), token: self.auth()?, body: fields.to_string() }).await
    }

    pub async fn clear_chat(&self, slug: &str) -> Result<()> {
        self.ok(Endpoint::ExecuteChatCommand { slug: slug.into(), token: self.auth()?, body: json!({ "command": "clear" }).to_string() })
            .await
    }

    /// The stream's title, category and mature flag (`stream_title`, `category`, `is_mature`).
    pub async fn stream_info(&self, slug: &str) -> Result<Value> {
        self.json(Endpoint::GetStreamInfo { slug: slug.into(), token: self.token().map(|t| format!("Bearer {t}")) }).await
    }

    pub async fn update_stream_info(&self, slug: &str, title: Option<&str>, category_id: Option<i64>, is_mature: Option<bool>, language: Option<&str>) -> Result<()> {
        let mut body = json!({ "tags": [] });
        if let Some(l) = language {
            body["language"] = json!(l);
        }
        if let Some(t) = title {
            body["stream_title"] = json!(t);
        }
        if let Some(c) = category_id {
            body["category_id"] = json!(c);
        }
        if let Some(m) = is_mature {
            body["is_mature"] = json!(m);
        }
        self.ok(Endpoint::UpdateChannelInfo { slug: slug.into(), token: self.auth()?, body: body.to_string() }).await
    }

    /// The mod log: moderation events of a chatroom, newest first.
    pub async fn chatroom_events(&self, chatroom_id: i64) -> Result<Vec<FeedEntry>> {
        let v: Value = self.json(Endpoint::GetChatroomEvents { chatroom_id, token: self.auth()? }).await?;
        Ok(feed(&v))
    }

    /// The activity feed: follows, subs, redemptions… of a channel, newest first.
    pub async fn channel_events(&self, slug: &str) -> Result<Vec<FeedEntry>> {
        let v: Value = self.json(Endpoint::GetChannelEvents { slug: slug.into(), token: self.auth()? }).await?;
        Ok(feed(&v))
    }

    pub async fn chat_identity(&self, channel_id: i64, user_id: i64) -> Result<ChatIdentity> {
        let v: Value =
            self.json(Endpoint::GetChatIdentity { channel_id, user_id, token: self.token().map(|t| format!("Bearer {t}")) }).await?;
        Ok(v.pointer("/data/identity").cloned().and_then(|i| serde_json::from_value(i).ok()).unwrap_or_default())
    }

    /// Sets the shown badges (types and v2 names) and the name colour.
    pub async fn update_chat_identity(&self, channel_id: i64, user_id: i64, badges: &[String], badges_v2: &[String], color: &str) -> Result<()> {
        let body = json!({
            "badges": badges,
            "badges_v2": badges_v2.iter().map(|n| json!({ "name": n })).collect::<Vec<_>>(),
            "color": color,
        })
        .to_string();
        self.ok(Endpoint::UpdateChatIdentity { channel_id, user_id, token: self.auth()?, body }).await
    }

    /// The room's live modes from web.kick.com; the channel detail's `chatroom` can be stale (a
    /// subscribers-only room read as open).
    pub async fn chat_settings(&self, channel_id: i64) -> Result<ChatSettings> {
        let v: Value = self.json(Endpoint::GetChatSettings { channel_id }).await?;
        Ok(serde_json::from_value(v.get("data").cloned().unwrap_or(Value::Null)).unwrap_or_default())
    }

    /// Changes the room's modes on web.kick.com, as Kick's mod view does: `fields` holds the settings to change,
    /// each as `{ "enabled": .., "duration_seconds": .. }` (e.g. `minimum_account_age`).
    pub async fn update_chat_settings(&self, channel_id: i64, fields: Value) -> Result<()> {
        self.ok(Endpoint::UpdateChatSettings { channel_id, token: self.auth()?, body: fields.to_string() }).await
    }

    pub async fn banned_words(&self, channel_id: i64) -> Result<Vec<String>> {
        let v: Value = self.json(Endpoint::GetChatBannedWords { channel_id, token: self.auth()? }).await?;
        Ok(v.pointer("/data/words")
            .and_then(Value::as_array)
            // `{word, permission}` objects (bare strings too, to be safe).
            .map(|w| {
                w.iter()
                    .filter_map(|w| w.as_str().or_else(|| w.get("word").and_then(Value::as_str)).map(str::to_string))
                    .collect()
            })
            .unwrap_or_default())
    }

    /// Adds and removes blocked words: each as `{word, permission: "PUBLIC"}`, as Kick's dashboard sends them.
    pub async fn update_banned_words(&self, channel_id: i64, additions: Vec<String>, removals: Vec<String>) -> Result<()> {
        let entry = |w: &String| json!({ "word": w, "permission": "PUBLIC" });
        let body = json!({
            "additions": additions.iter().map(entry).collect::<Vec<_>>(),
            "removals": removals.iter().map(entry).collect::<Vec<_>>(),
        })
        .to_string();
        self.ok(Endpoint::UpdateChatBannedWords { channel_id, token: self.auth()?, body }).await
    }

    pub async fn moderation_rules(&self, channel_id: i64) -> Result<ModerationRules> {
        self.data(Endpoint::GetChatModerationRules { channel_id, token: self.auth()? }).await
    }

    pub async fn update_moderation_rules(&self, channel_id: i64, rules: ModerationRules) -> Result<()> {
        let body = serde_json::to_string(&rules).unwrap_or_default();
        self.ok(Endpoint::UpdateChatModerationRules { channel_id, token: self.auth()?, body }).await
    }

    /// Whether the channel shows its viewer count (`show_view_count` of its settings).
    pub async fn show_view_count(&self, channel_id: i64) -> Result<Option<bool>> {
        let v: Value = self.json(Endpoint::GetChannelSettings { channel_id, token: self.auth()? }).await?;
        Ok(v.pointer("/data/show_view_count").and_then(Value::as_bool))
    }

    pub async fn set_show_view_count(&self, channel_id: i64, on: bool) -> Result<()> {
        let body = json!({ "show_view_count": on }).to_string();
        self.ok(Endpoint::UpdateChannelSettings { channel_id, token: self.auth()?, body }).await
    }

    pub async fn channel_goals(&self, slug: &str) -> Result<Vec<ChannelGoal>> {
        // Public: anyone sees a channel's goals.
        let token = self.auth().unwrap_or_default();
        let v: Value = self.json(Endpoint::GetChannelGoals { slug: slug.into(), token }).await?;
        let list = v.get("data").cloned().unwrap_or(v);
        Ok(serde_json::from_value(list).unwrap_or_default())
    }

    pub async fn goal_emotes(&self, slug: &str) -> Result<Vec<GoalEmote>> {
        let v: Value = self.json(Endpoint::GetChannelGoalEmotes { slug: slug.into(), token: self.auth()? }).await?;
        let list = v.get("data").cloned().unwrap_or(v);
        Ok(serde_json::from_value(list).unwrap_or_default())
    }

    /// Starts a goal of `kind` (`followers`, `subscriptions`, `kicks`) to `target`, until `end_date` (ISO) or
    /// open-ended, its bar showing `emote_id`.
    pub async fn create_goal(
        &self,
        slug: &str,
        kind: &str,
        target: i64,
        end_date: Option<String>,
        emote_id: Option<String>,
    ) -> Result<()> {
        let body = json!({
            "type": kind,
            // Open-ended follower / subscriber goals count the channel's total; Kicks goals only count new
            // ones (Kick refuses `true` for them).
            "count_from_creation": end_date.is_none() && kind != "kicks",
            "target_value": target,
            "end_date": end_date,
            "progress_bar_emoji_id": emote_id,
            "celebration_emoji_url": Value::Null,
        })
        .to_string();
        self.ok(Endpoint::CreateChannelGoal { slug: slug.into(), token: self.auth()?, body }).await
    }

    /// Ends a goal (Kick deletes it).
    pub async fn end_goal(&self, slug: &str, goal_id: &str) -> Result<()> {
        self.ok(Endpoint::DeleteChannelGoal { slug: slug.into(), goal_id: goal_id.into(), token: self.auth()? }).await
    }

    /// Raids (hosts) `username` with the channel's viewers: the `/host` chat command Kick's raid window sends.
    pub async fn raid(&self, slug: &str, username: &str) -> Result<()> {
        let body = json!({ "command": "host", "parameter": username }).to_string();
        self.ok(Endpoint::ExecuteChatCommand { slug: slug.into(), token: self.auth()?, body }).await
    }

    pub async fn chat_rules(&self, slug: &str) -> Result<Option<String>> {
        let v: Value = self.json(Endpoint::GetChatRules { slug: slug.into() }).await?;
        Ok(v.pointer("/data/rules").and_then(|r| r.as_str()).map(str::to_string).filter(|r| !r.trim().is_empty()))
    }

    pub async fn vote_poll(&self, slug: &str, option_id: i64) -> Result<()> {
        let body = json!({ "id": option_id }).to_string();
        self.ok(Endpoint::VoteInPoll { slug: slug.into(), token: self.auth()?, body }).await
    }

    pub async fn create_poll(&self, slug: &str, title: &str, options: &[String], duration: i64, result_display: i64) -> Result<()> {
        let body = json!({ "title": title, "options": options, "duration": duration, "result_display_duration": result_display }).to_string();
        self.ok(Endpoint::CreatePoll { slug: slug.into(), token: self.auth()?, body }).await
    }

    pub async fn delete_poll(&self, slug: &str) -> Result<()> {
        self.ok(Endpoint::DeletePoll { slug: slug.into(), token: self.auth()? }).await
    }

    pub async fn latest_prediction(&self, slug: &str) -> Result<Option<PredictionEvent>> {
        let e: PredictionEvent =
            self.data(Endpoint::GetLatestPrediction { slug: slug.into(), token: self.token().map(|t| format!("Bearer {t}")) }).await?;
        Ok(e.prediction.is_some().then_some(e))
    }

    /// The channel's recent predictions (to start one of them again).
    pub async fn recent_predictions(&self, slug: &str) -> Result<Vec<Prediction>> {
        let v: Value = self.json(Endpoint::GetRecentPredictions { slug: slug.into(), token: self.auth()? }).await?;
        Ok(v.pointer("/data/predictions").cloned().and_then(|p| serde_json::from_value(p).ok()).unwrap_or_default())
    }

    pub async fn vote_prediction(&self, slug: &str, outcome_id: &str, amount: i64) -> Result<()> {
        let body = json!({ "amount": amount, "outcome_id": outcome_id }).to_string();
        self.ok(Endpoint::VoteInPrediction { slug: slug.into(), token: self.auth()?, body }).await
    }

    pub async fn create_prediction(&self, slug: &str, title: &str, outcomes: &[String], duration: i64) -> Result<()> {
        let body = json!({ "title": title, "outcomes": outcomes, "duration": duration }).to_string();
        self.ok(Endpoint::CreatePrediction { slug: slug.into(), token: self.auth()?, body }).await
    }

    /// `LOCKED`, `CANCELLED`, or `RESOLVED` with the winner.
    pub async fn update_prediction(&self, slug: &str, id: &str, state: &str, winner: Option<&str>) -> Result<()> {
        let mut body = json!({ "state": state });
        if let Some(w) = winner {
            body["winning_outcome_id"] = json!(w);
        }
        self.ok(Endpoint::UpdatePrediction { slug: slug.into(), prediction_id: id.into(), token: self.auth()?, body: body.to_string() })
            .await
    }

    pub async fn channel_points(&self, slug: &str) -> Result<i64> {
        let v: Value = self.json(Endpoint::GetChannelPoints { slug: slug.into(), token: self.auth()? }).await?;
        Ok(v.pointer("/data/points").and_then(|p| p.as_i64()).unwrap_or(0))
    }

    /// The rewards viewers can redeem.
    pub async fn rewards(&self, slug: &str) -> Result<Vec<Reward>> {
        self.data(Endpoint::GetChannelRewards { slug: slug.into(), is_enabled: true }).await
    }

    /// All rewards with their paused state (for the broadcaster and mods).
    pub async fn manage_rewards(&self, slug: &str) -> Result<Vec<Reward>> {
        self.data(Endpoint::GetCustomChannelRewards { slug: slug.into(), token: self.auth()? }).await
    }

    pub async fn redeem_reward(&self, slug: &str, reward_id: &str, message: Option<&str>) -> Result<()> {
        let mut body = json!({ "transaction_id": transaction_id() });
        if let Some(m) = message.filter(|m| !m.trim().is_empty()) {
            body["message"] = json!(m);
        }
        self.ok(Endpoint::RedeemReward { slug: slug.into(), reward_id: reward_id.into(), token: self.auth()?, body: body.to_string() })
            .await
    }

    pub async fn pending_redemptions(&self, slug: &str) -> Result<Vec<Redemption>> {
        let v: Value = self
            .json(Endpoint::GetChannelRedemptions {
                slug: slug.to_lowercase(),
                token: self.auth()?,
                status: "pending".into(),
                reward_id: None,
                next_page_token: None,
            })
            .await?;
        Ok(v.pointer("/data/redemptions").cloned().and_then(|r| serde_json::from_value(r).ok()).unwrap_or_default())
    }

    /// A page of pending redemptions (of one reward, or all), and the token of the next page.
    pub async fn redemptions_page(&self, slug: &str, reward_id: Option<&str>, page: Option<&str>) -> Result<(Vec<Redemption>, Option<String>)> {
        let v: Value = self
            .json(Endpoint::GetChannelRedemptions {
                slug: slug.to_lowercase(),
                token: self.auth()?,
                status: "pending".into(),
                reward_id: reward_id.map(str::to_string),
                next_page_token: page.map(str::to_string),
            })
            .await?;
        let items = v.pointer("/data/redemptions").cloned().and_then(|r| serde_json::from_value(r).ok()).unwrap_or_default();
        let next = v.pointer("/data/next_page_token").and_then(|t| t.as_str()).filter(|t| !t.is_empty()).map(str::to_string);
        Ok((items, next))
    }

    /// Pending redemptions per reward: (reward id, count).
    pub async fn redemption_counts(&self, slug: &str) -> Result<Vec<(String, i64)>> {
        let v: Value = self.json(Endpoint::GetRedemptionMetadata { slug: slug.to_lowercase(), token: self.auth()? }).await?;
        Ok(v.pointer("/data/redemptions")
            .and_then(|r| r.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|i| Some((i.get("reward_id")?.as_str()?.to_string(), i.get("count").and_then(|c| c.as_i64()).unwrap_or(0))))
                    .collect()
            })
            .unwrap_or_default())
    }

    pub async fn resolve_redemptions(&self, slug: &str, ids: &[String], accept: bool) -> Result<()> {
        let body = json!({ "redemption_ids": ids }).to_string();
        let token = self.auth()?;
        if accept {
            self.ok(Endpoint::AcceptRedemptions { slug: slug.into(), token, body }).await
        } else {
            self.ok(Endpoint::RejectRedemptions { slug: slug.into(), token, body }).await
        }
    }

    pub async fn pause_reward(&self, slug: &str, reward_id: &str, paused: bool) -> Result<()> {
        let body = json!({ "is_paused": paused }).to_string();
        self.ok(Endpoint::PatchReward { slug: slug.into(), reward_id: reward_id.into(), token: self.auth()?, body }).await
    }

    pub async fn kicks_balance(&self) -> Result<i64> {
        let v: Value = self.json(Endpoint::GetKicksBalance { token: self.auth()? }).await?;
        Ok(v.pointer("/data/balance/available").and_then(|b| b.as_i64()).unwrap_or(0))
    }

    pub async fn gifts(&self) -> Result<Vec<Gift>> {
        self.data(Endpoint::GetGifts).await
    }

    /// The channel's gifted-subs leaderboard (public).
    pub async fn gift_leaderboard(&self, slug: &str) -> Result<Leaderboard> {
        let v: Value = self.json(Endpoint::GetGiftLeaderboard { slug: slug.into() }).await?;
        Ok(Leaderboard::from_gifts(&v))
    }

    /// The channel's KICKs leaderboard (public).
    pub async fn kicks_leaderboard(&self, channel_id: i64) -> Result<Leaderboard> {
        let v: Value = self.json(Endpoint::GetKicksLeaderboard { channel_id }).await?;
        Ok(Leaderboard::from_kicks(&v))
    }

    pub async fn pinned_gifts(&self, channel_id: i64) -> Result<Vec<GiftEvent>> {
        let v: Value = self.json(Endpoint::GetPinnedGifts { channel_id }).await?;
        Ok(v.pointer("/data/pinned_gifts").cloned().and_then(|r| serde_json::from_value(r).ok()).unwrap_or_default())
    }

    /// Sends a gift; returns the new balance when Kick reports it.
    pub async fn send_gift(&self, channel_id: i64, gift_id: &str, message: &str) -> Result<Option<i64>> {
        let body = json!({ "gift_id": gift_id, "message": message, "idempotency_key": transaction_id() }).to_string();
        let r = self.http().send(Endpoint::SendGift { token: self.auth()?, channel_id, body }.request()).await?;
        if !r.is_success() {
            return Err(Error::Other(error_text(r.status, &r.body)));
        }
        let v: Value = serde_json::from_str(&r.body).unwrap_or_default();
        Ok(v.pointer("/data/balance/available").and_then(|b| b.as_i64()))
    }
}

fn feed(v: &Value) -> Vec<FeedEntry> {
    v.pointer("/data/events").and_then(|e| e.as_array()).map(|a| a.iter().map(describe_feed_event).collect()).unwrap_or_default()
}

/// The sender of a message as a [`ChatSender`] badge list's types (for role checks).
pub fn badge_types(sender: &ChatSender) -> Vec<&str> {
    sender.badges().iter().map(|b| b.badge_type.as_str()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaderboards_decode() {
        let g = Leaderboard::from_gifts(&serde_json::from_str(
            r#"{"gifts":[{"user_id":1,"username":"a","quantity":"5"}],"gifts_enabled":true,"gifts_week":[],"gifts_week_enabled":false,"gifts_month":[{"username":"b","quantity":2}]}"#,
        ).unwrap());
        assert_eq!(g.lifetime.as_ref().unwrap()[0].quantity, 5);
        assert_eq!(g.week, None);
        assert_eq!(g.month.as_ref().unwrap()[0].username, "b");
        let k = Leaderboard::from_kicks(&serde_json::from_str(
            r#"{"data":{"kicks_gifts_lifetime":[{"quantity":310550,"user_id":7,"username":"z"}],"kicks_gifts_week":[],"kicks_gifts_week_enabled":true}}"#,
        ).unwrap());
        assert_eq!(k.lifetime.unwrap()[0].quantity, 310550);
        assert_eq!(k.week, Some(vec![]));
    }

    #[test]
    fn extra_events_decode() {
        let p = parse_extra(
            "App\\Events\\PollUpdateEvent",
            r#"{"poll":{"title":"Q","options":[{"id":0,"label":"a","votes":2},{"id":1,"label":"b","votes":"3"}],"duration":30,"remaining":20,"has_voted":false}}"#,
        );
        match p {
            Some(ExtraEvent::PollUpdate(poll)) => {
                assert_eq!(poll.total_votes(), 5);
                assert_eq!(poll.options[1].label, "b");
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(parse_extra("PollDeleteEvent", "[]"), Some(ExtraEvent::PollDelete));
        let pr = parse_extra(
            "PredictionCreated",
            r#"{"prediction":{"id":"x","title":"Win?","state":"ACTIVE","duration":120,"created_at":"2026-01-01T00:00:00Z","outcomes":[{"id":"a","title":"Yes","total_vote_amount":100,"top_users":[{"user_id":7,"username":"bob","amount":"60"}]}]}}"#,
        );
        let Some(ExtraEvent::Prediction(e)) = pr else { panic!() };
        let pred = e.prediction.unwrap();
        assert_eq!(pred.outcomes[0].top_users[0].username, "bob");
        assert_eq!(pred.outcomes[0].top_users[0].amount, 60);
        assert!(pred.is_active());
        assert_eq!(pred.total(), 100);
        assert!(pred.closes_at_ms().is_some());
        let k = parse_extra("KicksGifted", r#"{"message":"hi","sender":{"username":"bob"},"gift":{"gift_id":"hell_yeah","name":"Hell Yeah","amount":1}}"#);
        let Some(ExtraEvent::KicksGifted(g)) = k else { panic!() };
        assert_eq!(g.gift.unwrap().image_url(), "https://files.kick.com/kicks/gifts/hell-yeah.webp");
        assert!(parse_extra("ChatMessageEvent", "{}").is_none());
        let g = parse_extra(
            "App\\Events\\GoalProgressUpdateEvent",
            r#"{"id":"g1","type":"followers","current_value":116,"target_value":200,"status":"active","progress_bar_emoji_id":"39251","end_date":null}"#,
        );
        let Some(ExtraEvent::Goal(g)) = g else { panic!() };
        assert_eq!((g.kind.as_str(), g.remaining(), g.achieved()), ("followers", 84, false));
        assert_eq!(g.progress_bar_emoji_id.as_deref(), Some("39251"));
        assert!(parse_extra("GoalCreatedEvent", "{}").is_none());
    }

    #[test]
    fn ids_and_feeds() {
        let id = transaction_id();
        assert_eq!(id.len(), 26);
        assert_ne!(id, transaction_id());
        let e = describe_feed_event(&serde_json::json!({
            "event_type": "user_banned", "created_at": "t",
            "event_data": {"user": {"username": "mod"}, "banned": {"username": "bob"}, "ban": {"duration": 10}}
        }));
        assert_eq!(e.text, "mod timed out bob for 10 min");
        let me: ChannelMe = serde_json::from_str(r#"{"is_moderator":true,"subscription":null}"#).unwrap();
        assert!(me.can_moderate());
        assert!(!me.is_subscribed());
        assert!(me.celebrations.is_empty());
        let me: ChannelMe = serde_json::from_str(
            r#"{"celebrations":[{"id":"01JX","type":"subscription_renewed","created_at":"t","metadata":{"total_months":"7"}}]}"#,
        )
        .unwrap();
        assert_eq!(me.celebrations[0].id, "01JX");
        assert_eq!(me.celebrations[0].kind, "subscription_renewed");
        assert_eq!(me.celebrations[0].metadata.total_months, Some(7));
        assert_eq!(error_text(422, r#"{"message":"nope"}"#), "nope");
    }
}

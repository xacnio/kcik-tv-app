//! kick.com `api/v2/channels/{slug}` and `.../livestream`.

use super::chat::ChatMessage;
use super::common::{CategoryInfo, ImageInfo};
use super::de;
use serde::{Deserialize, Serialize};

pub const DEFAULT_BANNER_URL: &str = "https://kick.com/img/default-channel-banners/new-default-banner-1.webp";
pub const DEFAULT_OFFLINE_BANNER_URL: &str = "https://kick.com/img/default-channel-banners/offline-banner.webp";

/// The channel page; the current livestream is none while offline.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChannelDetail {
    #[serde(deserialize_with = "de::i64")]
    pub id: i64,
    #[serde(deserialize_with = "de::opt_i64")]
    pub user_id: Option<i64>,
    #[serde(deserialize_with = "de::string")]
    pub slug: String,
    #[serde(deserialize_with = "de::opt_bool")]
    pub is_banned: Option<bool>,
    /// The live HLS master playlist (present even while offline).
    #[serde(deserialize_with = "de::opt_string")]
    pub playback_url: Option<String>,
    #[serde(deserialize_with = "de::opt_bool")]
    pub vod_enabled: Option<bool>,
    #[serde(deserialize_with = "de::opt_bool")]
    pub subscription_enabled: Option<bool>,
    #[serde(deserialize_with = "de::opt_bool")]
    pub is_affiliate: Option<bool>,
    /// A string on this endpoint (`"2074395"`).
    #[serde(deserialize_with = "de::opt_i64")]
    pub followers_count: Option<i64>,
    /// Only with a token.
    #[serde(alias = "is_following", deserialize_with = "de::opt_bool")]
    pub following: Option<bool>,
    #[serde(deserialize_with = "de::opt")]
    pub banner_image: Option<ImageInfo>,
    #[serde(deserialize_with = "de::opt")]
    pub offline_banner_image: Option<ImageInfo>,
    #[serde(deserialize_with = "de::opt_bool")]
    pub verified: Option<bool>,
    #[serde(deserialize_with = "de::opt_bool")]
    pub can_host: Option<bool>,
    #[serde(deserialize_with = "de::opt")]
    pub user: Option<UserDetail>,
    #[serde(deserialize_with = "de::opt")]
    pub livestream: Option<LivestreamDetail>,
    #[serde(deserialize_with = "de::opt")]
    pub chatroom: Option<ChatroomInfo>,
    #[serde(deserialize_with = "de::vec")]
    pub subscriber_badges: Vec<SubscriberBadge>,
    #[serde(deserialize_with = "de::vec")]
    pub recent_categories: Vec<CategoryInfo>,
    #[serde(deserialize_with = "de::vec")]
    pub previous_livestreams: Vec<PreviousLivestream>,
}

impl ChannelDetail {
    pub fn chatroom_id(&self) -> Option<i64> {
        self.chatroom.as_ref().map(|c| c.id).filter(|id| *id != 0)
    }
    pub fn is_live(&self) -> bool {
        self.livestream.as_ref().is_some_and(|l| l.is_live.unwrap_or(true))
    }
    pub fn username(&self) -> &str {
        self.user.as_ref().and_then(|u| u.username.as_deref()).unwrap_or(&self.slug)
    }
    /// The owner's picture, or Kick's default avatar picked from the name as the app does.
    pub fn effective_profile_pic_url(&self) -> String {
        match self.user.as_ref().and_then(|u| u.profile_pic.as_deref()).filter(|p| !p.is_empty()) {
            Some(p) => p.to_string(),
            None => crate::format::default_avatar_url(self.username()),
        }
    }
    /// `banner_image.url`, else the offline banner's `src`, else Kick's default banner.
    pub fn effective_banner_url(&self) -> String {
        self.banner_image
            .as_ref()
            .and_then(|b| b.url.clone())
            .or_else(|| self.offline_banner_image.as_ref().and_then(|b| b.src.clone()))
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| DEFAULT_BANNER_URL.to_string())
    }
    /// Full-size offline banner `src` (the srcset's last entry is ~490 px), else the widest srcset entry, else default.
    pub fn effective_offline_banner_url(&self) -> String {
        self.offline_banner_image
            .as_ref()
            .and_then(|b| b.src.clone().filter(|u| !u.is_empty()).or_else(|| b.largest()))
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| DEFAULT_OFFLINE_BANNER_URL.to_string())
    }
    /// Subscriber badge image per month threshold, ascending (what chat badges look up).
    pub fn subscriber_badge_urls(&self) -> Vec<(i64, String)> {
        let mut out: Vec<(i64, String)> = self
            .subscriber_badges
            .iter()
            .filter_map(|b| Some((b.months?, b.badge_image.as_ref()?.src.clone()?)))
            .collect();
        out.sort_by_key(|(m, _)| *m);
        out
    }
    /// The badge for a subscriber of `months` months: the highest threshold not above it.
    pub fn subscriber_badge_for(&self, months: i64) -> Option<String> {
        self.subscriber_badge_urls().into_iter().rev().find(|(m, _)| *m <= months).map(|(_, url)| url)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UserDetail {
    #[serde(deserialize_with = "de::opt_i64")]
    pub id: Option<i64>,
    #[serde(deserialize_with = "de::opt_string")]
    pub username: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub bio: Option<String>,
    #[serde(alias = "profile_picture", alias = "profilepic", deserialize_with = "de::opt_string")]
    pub profile_pic: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub instagram: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub twitter: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub youtube: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub discord: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub tiktok: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub facebook: Option<String>,
}

/// The livestream inside [`ChannelDetail`]. Times are `2026-12-24 20:11:40` (UTC, no `T`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LivestreamDetail {
    #[serde(deserialize_with = "de::i64")]
    pub id: i64,
    #[serde(deserialize_with = "de::opt_string")]
    pub slug: Option<String>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub channel_id: Option<i64>,
    #[serde(deserialize_with = "de::opt_string")]
    pub session_title: Option<String>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub viewer_count: Option<i64>,
    #[serde(deserialize_with = "de::opt_bool")]
    pub is_live: Option<bool>,
    /// Usually null here; [`LivestreamResponse`] has it.
    #[serde(deserialize_with = "de::opt")]
    pub thumbnail: Option<ImageInfo>,
    #[serde(deserialize_with = "de::vec")]
    pub categories: Vec<CategoryInfo>,
    #[serde(deserialize_with = "de::opt_string")]
    pub created_at: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub start_time: Option<String>,
    /// Milliseconds; 0 while live.
    #[serde(deserialize_with = "de::opt_i64")]
    pub duration: Option<i64>,
    #[serde(deserialize_with = "de::strings")]
    pub tags: Vec<String>,
    /// ISO 639-1 (`en`).
    #[serde(deserialize_with = "de::opt_string")]
    pub lang_iso: Option<String>,
    /// The language's English name (`English`).
    #[serde(deserialize_with = "de::opt_string")]
    pub language: Option<String>,
    #[serde(alias = "mature", deserialize_with = "de::opt_bool")]
    pub is_mature: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatroomInfo {
    #[serde(deserialize_with = "de::i64")]
    pub id: i64,
    #[serde(deserialize_with = "de::opt_string")]
    pub chatable_type: Option<String>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub channel_id: Option<i64>,
    #[serde(deserialize_with = "de::opt_string")]
    pub chat_mode: Option<String>,
    #[serde(deserialize_with = "de::opt_bool")]
    pub slow_mode: Option<bool>,
    #[serde(deserialize_with = "de::opt_bool")]
    pub followers_mode: Option<bool>,
    #[serde(deserialize_with = "de::opt_bool")]
    pub subscribers_mode: Option<bool>,
    #[serde(deserialize_with = "de::opt_bool")]
    pub emotes_mode: Option<bool>,
    /// Slow mode interval, seconds.
    #[serde(deserialize_with = "de::opt_i64")]
    pub message_interval: Option<i64>,
    /// Followers mode minimum follow age, minutes.
    #[serde(deserialize_with = "de::opt_i64")]
    pub following_min_duration: Option<i64>,
    #[serde(deserialize_with = "de::opt")]
    pub pinned_message: Option<ChatMessage>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SubscriberBadge {
    #[serde(deserialize_with = "de::opt_i64")]
    pub id: Option<i64>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub channel_id: Option<i64>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub months: Option<i64>,
    #[serde(deserialize_with = "de::opt")]
    pub badge_image: Option<ImageInfo>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PreviousLivestream {
    #[serde(deserialize_with = "de::opt_i64")]
    pub id: Option<i64>,
    #[serde(deserialize_with = "de::opt_string")]
    pub slug: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub session_title: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub created_at: Option<String>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub duration: Option<i64>,
    #[serde(deserialize_with = "de::opt")]
    pub thumbnail: Option<ImageInfo>,
    #[serde(deserialize_with = "de::opt")]
    pub video: Option<super::video::VideoDetail>,
}

/// kick.com `api/v2/channels/{slug}/livestream`: `{"data": {...}}`, `{"data": null}` when offline.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LivestreamResponseWrapper {
    #[serde(deserialize_with = "de::opt")]
    pub data: Option<LivestreamResponse>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LivestreamResponse {
    #[serde(deserialize_with = "de::i64")]
    pub id: i64,
    #[serde(deserialize_with = "de::opt_string")]
    pub slug: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub session_title: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub playback_url: Option<String>,
    #[serde(alias = "viewer_count", deserialize_with = "de::opt_i64")]
    pub viewers: Option<i64>,
    #[serde(deserialize_with = "de::opt_bool")]
    pub is_live: Option<bool>,
    /// `2026-12-24T21:04:58.000000Z`.
    #[serde(deserialize_with = "de::opt_string")]
    pub created_at: Option<String>,
    #[serde(deserialize_with = "de::opt")]
    pub thumbnail: Option<ImageInfo>,
    #[serde(deserialize_with = "de::opt_string")]
    pub language: Option<String>,
    #[serde(deserialize_with = "de::opt_bool")]
    pub is_mature: Option<bool>,
    #[serde(deserialize_with = "de::strings")]
    pub tags: Vec<String>,
    /// This endpoint sends one `category` (with `parent_category`), not `categories`.
    #[serde(deserialize_with = "de::opt")]
    pub category: Option<CategoryInfo>,
    #[serde(deserialize_with = "de::vec")]
    pub categories: Vec<CategoryInfo>,
}

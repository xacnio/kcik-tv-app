//! web.kick.com `api/v1/livestreams` (home, browse, featured, a category's streams) and the
//! kick.com following lists.

use super::common::{CategoryInfo, ImageInfo, Pagination};
use super::de;
use serde::{Deserialize, Serialize};

/// `{"data":{"livestreams":[...],"pagination":{"next_cursor":...}},"message":"Success"}`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LiveStreamsResponse {
    #[serde(deserialize_with = "de::opt")]
    pub data: Option<LiveStreamsData>,
    /// Older responses carried it at the top level.
    #[serde(deserialize_with = "de::opt")]
    pub pagination: Option<Pagination>,
    #[serde(deserialize_with = "de::opt_string")]
    pub message: Option<String>,
}

impl LiveStreamsResponse {
    pub fn livestreams(&self) -> &[LiveStreamItem] {
        self.data.as_ref().map(|d| d.livestreams.as_slice()).unwrap_or_default()
    }
    pub fn into_livestreams(self) -> Vec<LiveStreamItem> {
        self.data.map(|d| d.livestreams).unwrap_or_default()
    }
    /// The cursor for the next page (`after`), wherever this response put it.
    pub fn next_cursor(&self) -> Option<&str> {
        self.data
            .as_ref()
            .and_then(|d| d.pagination.as_ref())
            .or(self.pagination.as_ref())
            .and_then(|p| p.next_cursor.as_deref())
            .filter(|c| !c.is_empty())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LiveStreamsData {
    #[serde(deserialize_with = "de::vec")]
    pub livestreams: Vec<LiveStreamItem>,
    #[serde(deserialize_with = "de::opt")]
    pub pagination: Option<Pagination>,
}

/// One live stream in a list. `id` is a UUID on web.kick.com, a number on the kick.com following list.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LiveStreamItem {
    #[serde(deserialize_with = "de::string")]
    pub id: String,
    #[serde(deserialize_with = "de::opt_string")]
    pub title: Option<String>,
    /// Kick's machine translation of the title, when the stream isn't in English.
    #[serde(deserialize_with = "de::opt_string")]
    pub translated_title: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub session_title: Option<String>,
    #[serde(deserialize_with = "de::i64")]
    pub viewer_count: i64,
    #[serde(deserialize_with = "de::opt_i64")]
    pub viewers: Option<i64>,
    #[serde(deserialize_with = "de::opt_bool")]
    pub show_view_count: Option<bool>,
    #[serde(deserialize_with = "de::opt")]
    pub thumbnail: Option<ImageInfo>,
    /// `2026-12-24T21:04:57Z`.
    #[serde(deserialize_with = "de::opt_string")]
    pub start_time: Option<String>,
    #[serde(deserialize_with = "de::opt")]
    pub channel: Option<StreamChannel>,
    #[serde(deserialize_with = "de::opt")]
    pub category: Option<CategoryInfo>,
    #[serde(deserialize_with = "de::vec")]
    pub categories: Vec<CategoryInfo>,
    /// ISO 639-1 code (`en`).
    #[serde(deserialize_with = "de::opt_string")]
    pub language: Option<String>,
    #[serde(deserialize_with = "de::strings")]
    pub caption_language_codes: Vec<String>,
    #[serde(deserialize_with = "de::opt_bool")]
    pub is_mature: Option<bool>,
    #[serde(deserialize_with = "de::strings")]
    pub tags: Vec<String>,
}

impl LiveStreamItem {
    /// `viewer_count`, or the older `viewers` when that is 0.
    pub fn viewer_count(&self) -> i64 {
        if self.viewer_count > 0 { self.viewer_count } else { self.viewers.unwrap_or(0) }
    }
    pub fn display_title(&self) -> Option<&str> {
        self.title.as_deref().or(self.session_title.as_deref())
    }
    /// The first category: `category`, else `categories[0]`.
    pub fn primary_category(&self) -> Option<&CategoryInfo> {
        self.category.as_ref().or(self.categories.first())
    }
}

/// The channel inside a stream list item (the kick.com following list nests name and picture in `user`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StreamChannel {
    #[serde(deserialize_with = "de::i64")]
    pub id: i64,
    #[serde(deserialize_with = "de::string")]
    pub slug: String,
    #[serde(deserialize_with = "de::opt_string")]
    pub username: Option<String>,
    #[serde(alias = "profile_picture", alias = "profilepic", deserialize_with = "de::opt_string")]
    pub profile_pic: Option<String>,
    #[serde(deserialize_with = "de::opt_bool")]
    pub verified: Option<bool>,
    #[serde(deserialize_with = "de::opt")]
    pub user: Option<StreamChannelUser>,
}

impl StreamChannel {
    pub fn display_name(&self) -> Option<&str> {
        self.username.as_deref().or_else(|| self.user.as_ref().and_then(|u| u.username.as_deref()))
    }
    pub fn picture(&self) -> Option<&str> {
        self.profile_pic.as_deref().or_else(|| self.user.as_ref().and_then(|u| u.profile_pic()))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StreamChannelUser {
    #[serde(deserialize_with = "de::opt_string")]
    pub username: Option<String>,
    #[serde(alias = "profile_pic", alias = "profile_picture", deserialize_with = "de::opt_string")]
    pub profilepic: Option<String>,
}

impl StreamChannelUser {
    pub fn profile_pic(&self) -> Option<&str> {
        self.profilepic.as_deref()
    }
}

/// kick.com `api/v2/channels/followed-page`: live and offline followed channels, numeric cursor.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FollowedChannelsResponse {
    #[serde(rename = "nextCursor", deserialize_with = "de::opt_i64")]
    pub next_cursor: Option<i64>,
    #[serde(deserialize_with = "de::vec")]
    pub channels: Vec<FollowedChannelItem>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FollowedChannelItem {
    #[serde(deserialize_with = "de::bool")]
    pub is_live: bool,
    #[serde(deserialize_with = "de::opt_string")]
    pub profile_picture: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub banner_picture: Option<String>,
    #[serde(deserialize_with = "de::string")]
    pub channel_slug: String,
    #[serde(deserialize_with = "de::i64")]
    pub viewer_count: i64,
    #[serde(deserialize_with = "de::opt_string")]
    pub category_name: Option<String>,
    #[serde(deserialize_with = "de::string")]
    pub user_username: String,
    #[serde(deserialize_with = "de::opt_string")]
    pub session_title: Option<String>,
}

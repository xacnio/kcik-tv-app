//! kick.com `api/v2/channels/{slug}/clips` (and the browse/category clip lists, same shape).

use super::de;
use serde::{Deserialize, Serialize};

/// `{"clips": [...], "nextCursor": "..."}`; the cursor is an opaque JSON string, passed back as is.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChannelClipsResponse {
    #[serde(deserialize_with = "de::vec")]
    pub clips: Vec<ChannelClip>,
    #[serde(rename = "nextCursor", alias = "next_cursor", deserialize_with = "de::opt_string")]
    pub next_cursor: Option<String>,
}

/// One clip. `duration` is in seconds. `livestream_id` and `category_id` come as strings.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChannelClip {
    #[serde(deserialize_with = "de::string")]
    pub id: String,
    #[serde(deserialize_with = "de::opt_i64")]
    pub livestream_id: Option<i64>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub category_id: Option<i64>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub channel_id: Option<i64>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub user_id: Option<i64>,
    #[serde(deserialize_with = "de::opt_string")]
    pub title: Option<String>,
    /// The HLS playlist (`playback_url` in web.kick.com's lists).
    #[serde(alias = "playback_url", deserialize_with = "de::opt_string")]
    pub clip_url: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub video_url: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub thumbnail_url: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub privacy: Option<String>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub duration: Option<i64>,
    /// What the app shows as the view count (`views_count` in web.kick.com's lists).
    #[serde(alias = "views_count", deserialize_with = "de::opt_i64")]
    pub view_count: Option<i64>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub views: Option<i64>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub likes_count: Option<i64>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub likes: Option<i64>,
    #[serde(deserialize_with = "de::opt_bool")]
    pub is_mature: Option<bool>,
    /// `2023-08-17T06:07:19.490719Z`.
    #[serde(deserialize_with = "de::opt_string")]
    pub created_at: Option<String>,
    /// Often `0001-01-01T00:00:00Z` (unset).
    #[serde(deserialize_with = "de::opt_string")]
    pub started_at: Option<String>,
    /// Offset into the VOD, seconds.
    #[serde(deserialize_with = "de::opt_i64")]
    pub vod_starts_at: Option<i64>,
    /// The broadcast the clip is from (`vod` on api/v2, `video` with its `offset` on web.kick.com).
    #[serde(alias = "video", deserialize_with = "de::opt")]
    pub vod: Option<ClipVod>,
    #[serde(deserialize_with = "de::opt")]
    pub category: Option<ClipCategory>,
    #[serde(deserialize_with = "de::opt")]
    pub creator: Option<ClipCreator>,
    #[serde(deserialize_with = "de::opt")]
    pub channel: Option<ClipChannel>,
}

impl ChannelClip {
    pub fn view_count(&self) -> i64 {
        self.view_count.or(self.views).unwrap_or(0)
    }

    /// Where in its broadcast the clip starts, seconds (web.kick.com tells it as the video's `offset`).
    pub fn starts_at(&self) -> Option<i64> {
        self.vod_starts_at.or_else(|| self.vod.as_ref().and_then(|v| v.offset))
    }
}

/// The broadcast a clip is from.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipVod {
    #[serde(deserialize_with = "de::opt_string")]
    pub id: Option<String>,
    /// Seconds into it (web.kick.com).
    #[serde(deserialize_with = "de::opt_i64")]
    pub offset: Option<i64>,
}

/// The clip's category; `parent_category` is just the parent's slug here.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipCategory {
    #[serde(deserialize_with = "de::opt_i64")]
    pub id: Option<i64>,
    #[serde(deserialize_with = "de::opt_string")]
    pub name: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub slug: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub parent_category: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipCreator {
    #[serde(deserialize_with = "de::opt_i64")]
    pub id: Option<i64>,
    #[serde(deserialize_with = "de::opt_string")]
    pub username: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub slug: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipChannel {
    #[serde(deserialize_with = "de::opt_i64")]
    pub id: Option<i64>,
    #[serde(deserialize_with = "de::opt_string")]
    pub username: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub slug: Option<String>,
    #[serde(alias = "profile_pic", deserialize_with = "de::opt_string")]
    pub profile_picture: Option<String>,
    #[serde(deserialize_with = "de::opt_bool")]
    pub is_verified: Option<bool>,
}

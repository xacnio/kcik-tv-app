//! VODs: kick.com `api/v2/channels/{slug}/videos` (the legacy list), web.kick.com
//! `api/v1/channels/{id}/videos` (current ids and per-broadcast frames) and the playback
//! endpoint that signs a VOD/DVR manifest.

use super::common::{CategoryInfo, ImageInfo};
use super::de;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// A legacy-list broadcast: `id` is the livestream id, `duration` ms (0 while live), times `2026-12-22 21:06:37` UTC.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ListChannelVideo {
    #[serde(deserialize_with = "de::i64")]
    pub id: i64,
    #[serde(deserialize_with = "de::opt_string")]
    pub slug: Option<String>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub channel_id: Option<i64>,
    #[serde(deserialize_with = "de::opt_string")]
    pub created_at: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub session_title: Option<String>,
    #[serde(deserialize_with = "de::opt_bool")]
    pub is_live: Option<bool>,
    #[serde(deserialize_with = "de::opt_string")]
    pub start_time: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub source: Option<String>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub duration: Option<i64>,
    #[serde(deserialize_with = "de::opt_string")]
    pub language: Option<String>,
    #[serde(deserialize_with = "de::opt_bool")]
    pub is_mature: Option<bool>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub viewer_count: Option<i64>,
    /// The channel's *current* thumbnail on every legacy item; see [`with_current_video_ids`].
    #[serde(deserialize_with = "de::opt")]
    pub thumbnail: Option<ImageInfo>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub views: Option<i64>,
    #[serde(deserialize_with = "de::opt")]
    pub video: Option<VideoDetail>,
    #[serde(deserialize_with = "de::vec")]
    pub categories: Vec<CategoryInfo>,
    #[serde(deserialize_with = "de::strings")]
    pub tags: Vec<String>,
}

impl ListChannelVideo {
    /// The id the playback endpoint takes.
    pub fn uuid(&self) -> Option<&str> {
        self.video.as_ref().and_then(|v| v.uuid.as_deref()).filter(|u| !u.is_empty())
    }
    pub fn live_stream_id(&self) -> Option<i64> {
        self.video.as_ref().and_then(|v| v.live_stream_id)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VideoDetail {
    #[serde(deserialize_with = "de::opt_i64")]
    pub id: Option<i64>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub live_stream_id: Option<i64>,
    #[serde(deserialize_with = "de::opt_string")]
    pub slug: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub uuid: Option<String>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub views: Option<i64>,
    #[serde(deserialize_with = "de::opt_string")]
    pub status: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub created_at: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub updated_at: Option<String>,
}

/// web.kick.com `api/v1/channels/{channelId}/videos`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WebChannelVideosResponse {
    #[serde(deserialize_with = "de::vec")]
    pub data: Vec<WebChannelVideo>,
}

/// A web.kick.com broadcast: `id` is the UUIDv7 playback accepts, `duration` seconds, times `2026-12-22T21:06:37Z`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WebChannelVideo {
    #[serde(deserialize_with = "de::opt_string")]
    pub id: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub title: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub start_time: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub end_time: Option<String>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub duration: Option<i64>,
    #[serde(deserialize_with = "de::opt_bool")]
    pub is_live: Option<bool>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub viewer_count: Option<i64>,
    #[serde(deserialize_with = "de::opt_string")]
    pub language: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub status: Option<String>,
    /// A frame from this broadcast (`srcSet` is empty).
    #[serde(deserialize_with = "de::opt")]
    pub thumbnail: Option<ImageInfo>,
    #[serde(deserialize_with = "de::opt")]
    pub category: Option<CategoryInfo>,
}

/// The legacy list has stale UUIDs the playback endpoint rejects and one thumbnail for all: takes each id and
/// frame from the web list, matched on start time to the second.
pub fn with_current_video_ids(videos: Vec<ListChannelVideo>, web: &[WebChannelVideo]) -> Vec<ListChannelVideo> {
    let current: HashMap<i64, &WebChannelVideo> = web
        .iter()
        .filter(|v| v.id.as_deref().is_some_and(|id| !id.trim().is_empty()))
        .filter_map(|v| Some((video_start_seconds(v.start_time.as_deref())?, v)))
        .collect();
    if current.is_empty() {
        return videos;
    }
    videos
        .into_iter()
        .map(|mut item| {
            let start = video_start_seconds(item.start_time.as_deref().or(item.created_at.as_deref()));
            let Some(found) = start.and_then(|s| current.get(&s)) else { return item };
            if let (Some(detail), Some(id)) = (item.video.as_mut(), found.id.as_ref()) {
                detail.uuid = Some(id.clone());
            }
            if let Some(src) = found.thumbnail.as_ref().and_then(|t| t.src.as_ref()).filter(|s| !s.trim().is_empty()) {
                let srcset = found.thumbnail.as_ref().and_then(|t| t.srcset.clone()).filter(|s| !s.is_empty());
                item.thumbnail = Some(ImageInfo { url: None, src: Some(src.clone()), srcset });
            }
            item
        })
        .collect()
}

/// Seconds since the epoch for `2026-12-11 23:26:07` (legacy) or `2026-12-11T23:26:07Z` (web).
fn video_start_seconds(value: Option<&str>) -> Option<i64> {
    let ms = crate::format::parse_iso_millis(&value?.trim().replace(' ', "T"))?;
    (ms > 0).then_some(ms / 1000)
}

/// The body web.kick.com's playback endpoint wants (what the web player sends, empty).
pub fn stream_playback_body() -> String {
    serde_json::json!({
        "video_player": { "player": {} },
        "video_session": {},
        "user_session": { "non_personalised_ads": true },
    })
    .to_string()
}

/// web.kick.com `POST api/v1/stream/{videoId}/playback`. URLs are signed and expire (~1 h): resolve, don't store.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StreamPlaybackResponse {
    #[serde(deserialize_with = "de::opt")]
    pub playback_url: Option<StreamPlaybackUrls>,
    #[serde(deserialize_with = "de::opt")]
    pub video_session: Option<StreamVideoSession>,
}

impl StreamPlaybackResponse {
    /// The VOD manifest (or the DVR archive with `prefer_dvr` while live), falling back to the other.
    pub fn url(&self, prefer_dvr: bool) -> Option<&str> {
        let u = self.playback_url.as_ref()?;
        let vod = u.vod.as_deref().filter(|s| !s.trim().is_empty());
        let dvr = u.dvr.as_deref().filter(|s| !s.trim().is_empty());
        if prefer_dvr { dvr.or(vod) } else { vod.or(dvr) }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StreamPlaybackUrls {
    #[serde(deserialize_with = "de::opt_string")]
    pub vod: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub dvr: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub live: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StreamVideoSession {
    #[serde(deserialize_with = "de::opt_string")]
    pub video_id: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub video_title: Option<String>,
    /// Seconds.
    #[serde(rename = "video_duration", deserialize_with = "de::opt_i64")]
    pub video_duration_seconds: Option<i64>,
    #[serde(rename = "video_language_code", deserialize_with = "de::opt_string")]
    pub language_code: Option<String>,
    /// `vod`, `live`, ...
    #[serde(rename = "video_stream_status", deserialize_with = "de::opt_string")]
    pub stream_status: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub video_series: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub creator_id: Option<String>,
}

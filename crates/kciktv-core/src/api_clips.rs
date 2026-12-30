//! Clips via web.kick.com `api/v1/clips` (`api/internal/v1/…/clips` answers 404): a draft of a live or past
//! broadcast, trimmed and named, then finalized. Both calls sit behind Kasada; the HTTP client's challenge
//! relay takes them through a browser.

use crate::api::KickApi;
use crate::endpoints::Endpoint;
use crate::error::{Error, Result};
use crate::models::de;
use serde::{Deserialize, Serialize};

/// How long a draft asks for (Kick's longest clip), in seconds.
pub const DRAFT_SECONDS: i64 = 180;
/// The shortest and longest clip Kick publishes, in seconds.
pub const MIN_CLIP_SECONDS: f64 = 10.;
pub const MAX_CLIP_SECONDS: f64 = 180.;
/// The longest clip title Kick takes (kick.com's form stops at 50).
pub const MAX_TITLE_CHARS: usize = 50;

/// What a draft is made from.
#[derive(Debug, Clone, PartialEq)]
pub enum ClipSource {
    /// The live stream's last minutes, by the live broadcast's video id (`vod_id`, [`KickApi::live_video_id`]).
    Live { video_id: String },
    /// A past broadcast (or the archive of the live one), by its video UUID, from `start` seconds in.
    Video { uuid: String, start: i64 },
}

/// One playable source of a draft.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipVideoSource {
    #[serde(deserialize_with = "de::opt_string")]
    pub format: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub source: Option<String>,
}

/// The editor part of a draft.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipEditorInfo {
    #[serde(deserialize_with = "de::vec")]
    pub video_sources: Vec<ClipVideoSource>,
    #[serde(deserialize_with = "de::opt_f64")]
    pub duration: Option<f64>,
}

/// kick.com's answer to a new clip: the draft's id, its video and how long it is (`ClipResponse` on Android).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipDraft {
    #[serde(deserialize_with = "de::string")]
    pub id: String,
    /// The draft's video (web.kick.com).
    #[serde(deserialize_with = "de::opt_string")]
    pub preview_url: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub url: Option<String>,
    #[serde(deserialize_with = "de::strings")]
    pub thumbnails: Vec<String>,
    #[serde(deserialize_with = "de::opt_f64")]
    pub source_duration: Option<f64>,
    #[serde(deserialize_with = "de::opt")]
    pub clip_editor: Option<ClipEditorInfo>,
}

impl ClipDraft {
    /// The video to preview and trim: `preview_url`, else `url`, else the editor's first source.
    pub fn video_url(&self) -> Option<&str> {
        self.preview_url
            .as_deref()
            .filter(|u| !u.trim().is_empty())
            .or_else(|| self.url.as_deref().filter(|u| !u.trim().is_empty()))
            .or_else(|| self.clip_editor.as_ref()?.video_sources.iter().find_map(|s| s.source.as_deref().filter(|u| !u.trim().is_empty())))
    }

    /// The draft's length in seconds (`source_duration`, else the editor's).
    pub fn duration(&self) -> f64 {
        self.source_duration
            .filter(|d| *d > 0.)
            .or_else(|| self.clip_editor.as_ref()?.duration.filter(|d| *d > 0.))
            .unwrap_or(DRAFT_SECONDS as f64)
    }
}

/// The published clip.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FinalizedClip {
    #[serde(deserialize_with = "de::string")]
    pub id: String,
    #[serde(deserialize_with = "de::opt_string")]
    pub thumbnail_url: Option<String>,
    #[serde(deserialize_with = "de::opt_f64")]
    pub duration: Option<f64>,
    #[serde(deserialize_with = "de::opt_string")]
    pub title: Option<String>,
}

/// The body that finalizes a draft: the part kept (whole seconds, as kick.com rounds them) and its title.
pub fn finalize_body(start: f64, duration: f64, title: &str) -> String {
    let duration = duration.max(MIN_CLIP_SECONDS).ceil() as i64;
    serde_json::json!({ "title": title, "trim_duration": duration, "trim_start": start.floor().max(0.) as i64 }).to_string()
}

/// web.kick.com's answers come as `{"data": …}`; older ones were bare.
fn enveloped<T: serde::de::DeserializeOwned + Default>(body: &str) -> T {
    #[derive(Deserialize)]
    struct Envelope<T> {
        data: Option<T>,
    }
    serde_json::from_str::<Envelope<T>>(body)
        .ok()
        .and_then(|e| e.data)
        .or_else(|| serde_json::from_str::<T>(body).ok())
        .unwrap_or_default()
}

/// kick.com `GET api/v2/channels/{slug}/info`: only the live broadcast's video id is read.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct ChannelInfo {
    #[serde(deserialize_with = "de::opt")]
    livestream: Option<InfoLivestream>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct InfoLivestream {
    #[serde(deserialize_with = "de::opt_string")]
    vod_id: Option<String>,
}

impl KickApi {
    fn clip_bearer(&self) -> Result<String> {
        self.token().map(|t| format!("Bearer {t}")).ok_or_else(|| Error::Config("not signed in".into()))
    }

    /// Asks Kick for a draft of [`DRAFT_SECONDS`] (needs the token).
    pub async fn create_clip_draft(&self, source: &ClipSource) -> Result<ClipDraft> {
        let token = self.clip_bearer()?;
        let body = match source {
            ClipSource::Live { video_id } => serde_json::json!({ "video_id": video_id }),
            ClipSource::Video { uuid, start } => serde_json::json!({ "video_id": uuid, "position": (*start).max(0) }),
        }
        .to_string();
        let reply = self.http().send(Endpoint::InitiateClip { token, body }.request()).await?;
        if !reply.is_success() {
            return Err(Error::Status { status: reply.status, body: reply.body });
        }
        let draft: ClipDraft = enveloped(&reply.body);
        if draft.id.trim().is_empty() {
            return Err(Error::Other("the draft has no id".into()));
        }
        Ok(draft)
    }

    /// The video id of the broadcast live on channel `slug` (what a live clip is made from); none when offline.
    pub async fn live_video_id(&self, slug: &str) -> Result<Option<String>> {
        let info: ChannelInfo = self.http().send(Endpoint::GetChannelInfo { slug: slug.into() }.request()).await?.into_json()?;
        Ok(info.livestream.and_then(|l| l.vod_id).filter(|id| !id.trim().is_empty()))
    }

    /// Publishes draft `clip_id` from `source`, keeping `duration` seconds from `start` (seconds into the draft).
    pub async fn finalize_clip(&self, source: &ClipSource, clip_id: &str, start: f64, duration: f64, title: &str) -> Result<FinalizedClip> {
        let token = self.clip_bearer()?;
        let body = finalize_body(start, duration, title);
        let _ = source;
        let request = Endpoint::FinalizeWebClip { clip_id: clip_id.into(), token, body };
        let reply = self.http().send(request.request()).await?;
        if !reply.is_success() {
            return Err(Error::Status { status: reply.status, body: reply.body });
        }
        // Some answers carry no clip; the id is the draft's then.
        let mut clip: FinalizedClip = enveloped(&reply.body);
        if clip.id.trim().is_empty() {
            clip.id = clip_id.to_string();
        }
        Ok(clip)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draft_reads_android_shape() {
        let draft: ClipDraft = serde_json::from_str(
            r#"{"id":"clip_1","url":null,"thumbnails":["a.jpg"],"source_duration":"175","clip_editor":{"video_sources":[{"format":"hls","source":"https://x/m.m3u8"}],"duration":175}}"#,
        )
        .unwrap();
        assert_eq!(draft.id, "clip_1");
        assert_eq!(draft.video_url(), Some("https://x/m.m3u8"));
        assert_eq!(draft.duration(), 175.);
        let bare: ClipDraft = serde_json::from_str(r#"{"id":"c","url":"https://x/v.mp4"}"#).unwrap();
        assert_eq!(bare.video_url(), Some("https://x/v.mp4"));
        assert_eq!(bare.duration(), DRAFT_SECONDS as f64);
    }

    #[test]
    fn finalize_body_is_whole_seconds() {
        let body: serde_json::Value = serde_json::from_str(&finalize_body(12.7, 59.6, "Hi \"there\"")).unwrap();
        assert_eq!(body["trim_start"], 12);
        assert_eq!(body["trim_duration"], 60);
        assert_eq!(body["title"], "Hi \"there\"");
    }

    #[test]
    fn web_answers_are_enveloped() {
        let draft: ClipDraft =
            enveloped(r#"{"data":{"id":"clip_9","source_duration":180,"preview_url":"https://x/p.m3u8"},"message":"ok"}"#);
        assert_eq!(draft.id, "clip_9");
        assert_eq!(draft.video_url(), Some("https://x/p.m3u8"));
        assert_eq!(draft.duration(), 180.);
        let bare: FinalizedClip = enveloped(r#"{"id":"clip_2","title":"t"}"#);
        assert_eq!(bare.id, "clip_2");
    }

    #[test]
    fn clip_endpoints() {
        let r = Endpoint::InitiateClip { token: "T".into(), body: "{}".into() }.request();
        assert_eq!(r.url, "https://web.kick.com/api/v1/clips");
        let r = Endpoint::FinalizeWebClip { clip_id: "c".into(), token: "T".into(), body: "{}".into() }.request();
        assert_eq!(r.url, "https://web.kick.com/api/v1/clips/c/finalize");
        let r = Endpoint::GetChannelInfo { slug: "s".into() }.request();
        assert_eq!(r.url, "https://kick.com/api/v2/channels/s/info");
    }
}

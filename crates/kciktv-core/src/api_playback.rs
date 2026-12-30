//! Lookups the desktop player needs beyond [`crate::api`]: a clip's playable details and one past broadcast's
//! listing (title, start, length), as the Android app's `VodManager` resolves them.

use crate::api::KickApi;
use crate::endpoints::Endpoint;
use crate::error::{Error, Result};
use crate::models::{ChannelClip, WebChannelVideo, de};
use serde::{Deserialize, Serialize};

/// kick.com `GET api/v2/clips/{id}/play`: `{"clip": {...}}`, a clip with its channel and category.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipPlayResponse {
    #[serde(deserialize_with = "de::opt")]
    pub clip: Option<ChannelClip>,
}

/// One clip from web.kick.com: `{"data": {...}}`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct WebClipResponse {
    #[serde(deserialize_with = "de::opt")]
    data: Option<ChannelClip>,
}

impl ChannelClip {
    /// The HLS playlist (or MP4) to play: `video_url`, else `clip_url`.
    pub fn playback_url(&self) -> Option<&str> {
        self.video_url.as_deref().filter(|u| !u.trim().is_empty()).or(self.clip_url.as_deref().filter(|u| !u.trim().is_empty()))
    }
}

/// kick.com `GET api/v2/clips/{id}/download`: `{"url": "...mp4"}` (signed in only).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipDownloadResponse {
    #[serde(deserialize_with = "de::opt_string")]
    pub url: Option<String>,
}

impl KickApi {
    /// The UUID the playback endpoint takes for broadcast `livestream_id`; with `or_live`, the live item if none match.
    pub async fn broadcast_video_id(&self, slug: &str, livestream_id: i64, or_live: bool) -> Result<Option<String>> {
        let videos = self.channel_videos_current(slug).await?;
        let uuid = |v: &crate::models::ListChannelVideo| {
            v.video.as_ref().and_then(|d| d.uuid.clone()).filter(|u| !u.trim().is_empty())
        };
        let found = videos.iter().find(|v| v.id == livestream_id).and_then(uuid);
        Ok(found.or_else(|| if or_live { videos.iter().filter(|v| v.is_live == Some(true)).find_map(uuid) } else { None }))
    }

    /// The live broadcast's DVR archive (multivariant playlist), as Android's `PlayerManager` finds it.
    pub async fn live_dvr_url(&self, slug: &str, livestream_id: i64) -> Result<Option<String>> {
        let Some(uuid) = self.broadcast_video_id(slug, livestream_id, true).await? else { return Ok(None) };
        let reply = self.stream_playback(&uuid).await?;
        Ok(reply.playback_url.and_then(|u| u.dvr).filter(|u| !u.trim().is_empty()))
    }

    /// The MP4 address of a clip, for saving it (needs a signed-in token).
    pub async fn clip_download_url(&self, clip_id: &str) -> Result<String> {
        let token = self.token().map(|t| format!("Bearer {t}"));
        if token.is_none() {
            return Err(Error::Config("not signed in".into()));
        }
        let reply: ClipDownloadResponse = self
            .http()
            .send(Endpoint::GetClipDownload { clip_id: clip_id.trim().into(), token }.request())
            .await?
            .into_json()?;
        reply.url.filter(|u| !u.trim().is_empty()).ok_or_else(|| Error::Other("no download address".into()))
    }

    /// A clip by id (`clip_…`): web.kick.com first, else api/v2's play details (older clips).
    pub async fn clip_play(&self, clip_id: &str) -> Result<ChannelClip> {
        let clip_id = clip_id.trim();
        let web = async {
            let reply: WebClipResponse =
                self.http().send(Endpoint::GetWebClip { clip_id: clip_id.into() }.request()).await?.into_json()?;
            reply.data.filter(|c| c.playback_url().is_some()).ok_or_else(|| Error::Other(format!("clip {clip_id} not found")))
        };
        match web.await {
            Ok(mut clip) => {
                clip.vod_starts_at = clip.starts_at();
                Ok(clip)
            }
            Err(web_error) => {
                let older = async {
                    let reply: ClipPlayResponse =
                        self.http().send(Endpoint::GetClipPlayDetails { clip_id: clip_id.into() }.request()).await?.into_json()?;
                    reply.clip.ok_or_else(|| Error::Other(format!("clip {clip_id} not found")))
                };
                older.await.map_err(|_| web_error)
            }
        }
    }

    /// One past broadcast from web.kick.com's list of the channel's videos, by its (current) id.
    pub async fn web_channel_video(&self, channel_id: i64, video_id: &str) -> Result<Option<WebChannelVideo>> {
        let list = self.web_channel_videos(channel_id).await?;
        Ok(list.data.into_iter().find(|v| v.id.as_deref().is_some_and(|id| id.eq_ignore_ascii_case(video_id.trim()))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_clip_decodes() {
        let json = r#"{"data":{"category":{"id":15,"name":"Just Chatting","slug":"just-chatting"},
            "channel":{"id":668,"is_verified":true,"profile_picture":"https://p","slug":"eddie","username":"Eddie"},
            "duration":30,"id":"clip_01H8","playback_url":"https://clips.kick.com/x/playlist.m3u8",
            "thumbnail_url":"https://clips.kick.com/x/thumbnail.png","title":"soda","views_count":357338,
            "video":{"id":"01a2","offset":4390}}}"#;
        let clip = serde_json::from_str::<WebClipResponse>(json).unwrap().data.unwrap();
        assert_eq!(clip.playback_url(), Some("https://clips.kick.com/x/playlist.m3u8"));
        assert_eq!(clip.view_count(), 357338);
        assert_eq!(clip.channel.unwrap().username.as_deref(), Some("Eddie"));
    }

    #[test]
    fn clip_play_decodes() {
        let json = r#"{"clip":{"id":"clip_01H8","channel_id":668,"title":"soda","clip_url":"https://c/x.m3u8",
            "video_url":"","duration":30,"started_at":"2023-08-17T06:05:29Z",
            "channel":{"id":668,"username":"Eddie","slug":"eddie","profile_picture":"https://p"}}}"#;
        let reply: ClipPlayResponse = serde_json::from_str(json).unwrap();
        let clip = reply.clip.unwrap();
        assert_eq!(clip.id, "clip_01H8");
        assert_eq!(clip.playback_url(), Some("https://c/x.m3u8"));
        assert_eq!(clip.channel.unwrap().slug.as_deref(), Some("eddie"));
    }
}

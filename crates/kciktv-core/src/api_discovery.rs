//! Typed calls the desktop's discovery pages need beyond [`crate::api`]: following a channel,
//! its links, drops, and the browse / category clip lists.

use crate::api::KickApi;
use crate::endpoints::Endpoint;
use crate::error::{Error, Result};
use crate::models::de;
use crate::models::{ChannelClip, ChannelClipsResponse, LiveStreamItem, TopCategory};
use serde::{Deserialize, Serialize};

/// One of the links a channel shows under its About (`api/v1/channels/{slug}/links`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChannelLink {
    #[serde(deserialize_with = "de::opt_i64")]
    pub id: Option<i64>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub channel_id: Option<i64>,
    #[serde(deserialize_with = "de::opt_string")]
    pub title: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub description: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub link: Option<String>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub order: Option<i64>,
    #[serde(deserialize_with = "de::opt")]
    pub image: Option<ChannelLinkImage>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChannelLinkImage {
    #[serde(deserialize_with = "de::opt_string")]
    pub url: Option<String>,
}

/// `{"data": [...]}` of [`DropCampaign`]s.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DropCampaignsResponse {
    #[serde(deserialize_with = "de::vec")]
    pub data: Vec<DropCampaign>,
}

/// A drops campaign: watch a category (or some of its channels) to earn rewards.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DropCampaign {
    #[serde(deserialize_with = "de::string")]
    pub id: String,
    #[serde(deserialize_with = "de::opt_string")]
    pub name: Option<String>,
    /// `active` or `expired`.
    #[serde(deserialize_with = "de::opt_string")]
    pub status: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub starts_at: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub ends_at: Option<String>,
    /// Set when a reward needs a linked game account.
    #[serde(deserialize_with = "de::opt_string")]
    pub connect_url: Option<String>,
    /// The organizer's page about the campaign.
    #[serde(deserialize_with = "de::opt_string")]
    pub url: Option<String>,
    #[serde(deserialize_with = "de::opt")]
    pub rule: Option<DropRule>,
    #[serde(deserialize_with = "de::opt")]
    pub category: Option<DropCategory>,
    #[serde(deserialize_with = "de::opt")]
    pub organization: Option<DropOrganization>,
    #[serde(deserialize_with = "de::vec")]
    pub rewards: Vec<DropReward>,
    /// Empty: any channel streaming the category counts.
    #[serde(deserialize_with = "de::vec")]
    pub channels: Vec<DropChannel>,
}

impl DropCampaign {
    pub fn is_active(&self) -> bool {
        self.status.as_deref() == Some("active")
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DropRule {
    #[serde(deserialize_with = "de::opt_i64")]
    pub id: Option<i64>,
    #[serde(deserialize_with = "de::opt_string")]
    pub name: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DropCategory {
    #[serde(deserialize_with = "de::opt_i64")]
    pub id: Option<i64>,
    #[serde(deserialize_with = "de::opt_string")]
    pub name: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub slug: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub image_url: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DropOrganization {
    #[serde(deserialize_with = "de::opt_string")]
    pub id: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub name: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub logo_url: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DropReward {
    #[serde(deserialize_with = "de::string")]
    pub id: String,
    #[serde(deserialize_with = "de::opt_string")]
    pub name: Option<String>,
    /// Relative to Kick's CDN; see [`drop_reward_image_url`].
    #[serde(deserialize_with = "de::opt_string")]
    pub image_url: Option<String>,
    /// Minutes of watching needed.
    #[serde(deserialize_with = "de::opt_i64")]
    pub required_units: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DropChannel {
    #[serde(deserialize_with = "de::opt_i64")]
    pub id: Option<i64>,
    #[serde(deserialize_with = "de::opt_string")]
    pub slug: Option<String>,
    #[serde(deserialize_with = "de::opt")]
    pub user: Option<DropChannelUser>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DropChannelUser {
    #[serde(deserialize_with = "de::opt_i64")]
    pub id: Option<i64>,
    #[serde(deserialize_with = "de::opt_string")]
    pub username: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub profile_picture: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct DropLivestreamsResponse {
    #[serde(deserialize_with = "de::vec")]
    data: Vec<LiveStreamItem>,
}

/// A reward's picture: `image_url` is relative to Kick's CDN.
pub fn drop_reward_image_url(path: &str) -> Option<String> {
    let p = path.trim();
    if p.is_empty() {
        None
    } else if p.starts_with("http") {
        Some(p.to_string())
    } else {
        Some(format!("https://ext.cdn.kick.com/{}?width=176,format=webp,quality=75", p.trim_start_matches('/')))
    }
}

/// `api/v1/subcategories/{slug}/toggle-follow`'s answer: `deleted_at` is set when the toggle
/// unfollowed.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct ToggleFollowResponse {
    #[serde(deserialize_with = "de::opt_string")]
    deleted_at: Option<String>,
}

/// A social handle as the channel's owner typed it (`name`, `@name` or a whole URL), as the
/// URL to open; `base` is the site with a trailing slash (`https://instagram.com/`). TikTok
/// handles get an `@`.
pub fn social_url(handle: &str, base: &str) -> Option<String> {
    let h = handle.trim();
    if h.is_empty() {
        return None;
    }
    if h.starts_with("http://") || h.starts_with("https://") {
        return Some(h.to_string());
    }
    let h = if base.contains("tiktok.com") && !h.starts_with('@') { format!("@{h}") } else { h.to_string() };
    Some(format!("{base}{h}"))
}

/// Kick's clip lists can answer a page with no clips but a next cursor (filtered server side);
/// follow such cursors for a few pages so a list doesn't look empty while it has more.
async fn skip_empty_pages<F, Fut>(mut cursor: Option<String>, mut fetch: F) -> Result<ChannelClipsResponse>
where
    F: FnMut(Option<String>) -> Fut,
    Fut: std::future::Future<Output = Result<ChannelClipsResponse>>,
{
    const MAX_PAGES: usize = 4;
    let mut page = fetch(cursor.clone()).await?;
    for _ in 1..MAX_PAGES {
        let next = page.next_cursor.clone().filter(|c| !c.is_empty());
        if !page.clips.is_empty() || next.is_none() || next == cursor {
            break;
        }
        cursor = next;
        page = fetch(cursor.clone()).await?;
    }
    Ok(page)
}

/// A clip list from web.kick.com: `{"data": {"clips": [...], "cursor": "..."}}`.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct WebClips {
    #[serde(deserialize_with = "de::opt")]
    data: Option<WebClipsData>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct WebClipsData {
    #[serde(deserialize_with = "de::vec")]
    clips: Vec<ChannelClip>,
    #[serde(deserialize_with = "de::opt_string")]
    cursor: Option<String>,
}

impl From<WebClips> for ChannelClipsResponse {
    fn from(page: WebClips) -> Self {
        let data = page.data.unwrap_or_default();
        let clips = data
            .clips
            .into_iter()
            .map(|mut c| {
                // web.kick.com nests these; api/v2's lists had them at the top level.
                c.channel_id = c.channel_id.or_else(|| c.channel.as_ref().and_then(|ch| ch.id));
                c.category_id = c.category_id.or_else(|| c.category.as_ref().and_then(|cat| cat.id));
                c.user_id = c.user_id.or_else(|| c.creator.as_ref().and_then(|u| u.id));
                c
            })
            .collect();
        ChannelClipsResponse { clips, next_cursor: data.cursor.filter(|c| !c.is_empty()) }
    }
}

/// [`crate::api::clip_sort`]'s sort as web.kick.com's clip lists spell it (`view` there is `views`).
fn web_clip_sort(sort: &str) -> &str {
    if sort == crate::api::clip_sort::VIEWS { "views" } else { sort }
}

/// Category and channel ids by slug (web.kick.com's clip lists are by id; they don't change).
static CLIP_LIST_IDS: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, i64>>> =
    std::sync::LazyLock::new(Default::default);

impl KickApi {
    /// The id behind `key` (`category:<slug>`, `channel:<slug>`), looked up once with `lookup`.
    async fn clip_list_id<F, Fut>(&self, key: String, lookup: F) -> Result<i64>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<i64>>,
    {
        if let Some(id) = CLIP_LIST_IDS.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
            return Ok(*id);
        }
        let id = lookup().await?;
        if id > 0 {
            CLIP_LIST_IDS.lock().unwrap_or_else(|e| e.into_inner()).insert(key, id);
        }
        Ok(id)
    }

    fn discovery_bearer(&self) -> Result<String> {
        self.token().map(|t| format!("Bearer {t}")).ok_or_else(|| Error::Config("not signed in".into()))
    }

    /// Follows `slug` (needs the token).
    pub async fn follow_channel(&self, slug: &str) -> Result<()> {
        let token = self.discovery_bearer()?;
        self.http().send(Endpoint::FollowChannel { slug: slug.into(), token }.request()).await?.into_ok()
    }

    /// Turns the go-live notifications of a followed channel on or off (needs the token).
    pub async fn set_channel_notifications(&self, slug: &str, enabled: bool) -> Result<()> {
        let token = self.discovery_bearer()?;
        self.http().send(Endpoint::UpdateChannelNotifications { slug: slug.into(), token, enabled }.request()).await?.into_ok()
    }

    /// Unfollows `slug` (needs the token).
    pub async fn unfollow_channel(&self, slug: &str) -> Result<()> {
        let token = self.discovery_bearer()?;
        self.http().send(Endpoint::UnfollowChannel { slug: slug.into(), token }.request()).await?.into_ok()
    }

    /// Follows or unfollows a category (needs the token); true when it is followed now.
    pub async fn toggle_category_follow(&self, slug: &str) -> Result<bool> {
        let token = self.discovery_bearer()?;
        let reply: ToggleFollowResponse =
            self.http().send(Endpoint::ToggleCategoryFollow { slug: slug.into(), token }.request()).await?.into_json()?;
        Ok(reply.deleted_at.as_deref().is_none_or(str::is_empty))
    }

    /// The categories the user follows (needs the token).
    pub async fn followed_categories(&self) -> Result<Vec<TopCategory>> {
        let token = self.discovery_bearer()?;
        self.http().send(Endpoint::GetFollowedCategories { token }.request()).await?.into_json()
    }

    /// Every drops campaign (with the token when signed in).
    pub async fn drop_campaigns(&self) -> Result<Vec<DropCampaign>> {
        let token = self.token().map(|t| format!("Bearer {t}"));
        let reply: DropCampaignsResponse = self.http().send(Endpoint::GetDropCampaigns { token }.request()).await?.into_json()?;
        Ok(reply.data)
    }

    /// The active campaigns of one (sub)category.
    pub async fn category_drop_campaigns(&self, category_id: i64) -> Result<Vec<DropCampaign>> {
        Ok(self.drop_campaigns().await?.into_iter().filter(|c| c.is_active() && c.category.as_ref().and_then(|k| k.id) == Some(category_id)).collect())
    }

    /// The drops-enabled live streams of a campaign; `lang_code` is required by Kick.
    pub async fn drop_campaign_livestreams(&self, campaign_id: &str, lang_code: &str) -> Result<Vec<LiveStreamItem>> {
        let endpoint = Endpoint::GetDropCampaignLivestreams { campaign_id: campaign_id.into(), lang_code: lang_code.into() };
        let reply: DropLivestreamsResponse = self.http().send(endpoint.request()).await?.into_json()?;
        Ok(reply.data)
    }

    /// The drops-enabled streams of several campaigns, merged (one per channel), most viewers
    /// first. Fails only when every campaign does.
    pub async fn drop_streams(&self, campaign_ids: &[String], lang_code: &str) -> Result<Vec<LiveStreamItem>> {
        let results = futures_util::future::join_all(campaign_ids.iter().map(|id| self.drop_campaign_livestreams(id, lang_code))).await;
        let mut streams = Vec::new();
        let mut last_error = None;
        let mut any_ok = false;
        for r in results {
            match r {
                Ok(list) => {
                    any_ok = true;
                    streams.extend(list);
                }
                Err(e) => last_error = Some(e),
            }
        }
        if !any_ok {
            if let Some(e) = last_error {
                return Err(e);
            }
        }
        let mut seen = std::collections::HashSet::new();
        streams.retain(|s| seen.insert(s.channel.as_ref().map(|c| c.id.to_string()).unwrap_or_else(|| s.id.clone())));
        streams.sort_by_key(|s| std::cmp::Reverse(s.viewer_count()));
        Ok(streams)
    }

    /// The channel's links, in their order.
    pub async fn channel_links(&self, slug: &str) -> Result<Vec<ChannelLink>> {
        let mut links: Vec<ChannelLink> =
            self.http().send(Endpoint::GetChannelLinks { slug: slug.into() }.request()).await?.into_json()?;
        links.sort_by_key(|l| l.order.unwrap_or(i64::MAX));
        Ok(links)
    }

    /// Clips from all of Kick; `sort` and `time` from [`crate::api::clip_sort`]. Empty pages
    /// are skipped (see [`skip_empty_pages`]).
    pub async fn browse_clips(&self, sort: &str, time: &str, cursor: Option<String>) -> Result<ChannelClipsResponse> {
        skip_empty_pages(cursor, |cursor| async move {
            let endpoint = Endpoint::GetWebClips { sort: web_clip_sort(sort).into(), time: time.into(), cursor };
            Ok(self.http().send(endpoint.request()).await?.into_json::<WebClips>()?.into())
        })
        .await
    }

    /// A category's clips; `sort` and `time` from [`crate::api::clip_sort`]. Empty pages are
    /// skipped (see [`skip_empty_pages`]).
    pub async fn category_clips(&self, slug: &str, sort: &str, time: &str, cursor: Option<String>) -> Result<ChannelClipsResponse> {
        let category_id = self.clip_list_id(format!("category:{}", slug.to_lowercase()), || async { Ok(self.subcategory(slug).await?.id) }).await?;
        skip_empty_pages(cursor, |cursor| async move {
            let endpoint = Endpoint::GetWebCategoryClips { category_id, sort: web_clip_sort(sort).into(), time: time.into(), cursor };
            let mut req = endpoint.request();
            req.force_proxy = self.http().is_geo_blocked(&crate::api::category_slug_key(slug));
            Ok(self.http().send(req).await?.into_json::<WebClips>()?.into())
        })
        .await
    }

    /// A channel's clips (web.kick.com, by the channel's id), with empty pages skipped (see [`skip_empty_pages`]).
    pub async fn channel_clips_filled(&self, slug: &str, cursor: Option<String>, sort: &str, time: &str) -> Result<ChannelClipsResponse> {
        let channel_id = self.clip_list_id(format!("channel:{}", slug.to_lowercase()), || async { Ok(self.channel(slug).await?.id) }).await?;
        skip_empty_pages(cursor, |cursor| async move {
            let endpoint = Endpoint::GetWebChannelClips { channel_id, sort: web_clip_sort(sort).into(), time: time.into(), cursor };
            Ok(self.http().send(endpoint.request()).await?.into_json::<WebClips>()?.into())
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_clip_pages() {
        let body = r#"{"data":{"clips":[{"category":{"id":15,"name":"Just Chatting","slug":"just-chatting"},
            "channel":{"id":668,"is_verified":true,"profile_picture":"https://x/p.webp","slug":"eddie","username":"Eddie"},
            "created_at":"2026-12-27T22:34:27.5095Z","creator":{"id":1,"slug":"a","username":"A"},"duration":48,
            "id":"clip_01","is_mature":false,"playback_url":"https://clips.kick.com/c/playlist.m3u8",
            "thumbnail_url":"https://clips.kick.com/c/thumbnail.webp","title":"t","views_count":1318}],
            "cursor":"eyJpZCI6ImNsaXBfMDEifQ=="},"message":"success"}"#;
        let page: ChannelClipsResponse = serde_json::from_str::<WebClips>(body).unwrap().into();
        assert_eq!(page.next_cursor.as_deref(), Some("eyJpZCI6ImNsaXBfMDEifQ=="));
        let clip = &page.clips[0];
        assert_eq!(clip.view_count(), 1318);
        assert_eq!(clip.duration, Some(48));
        assert_eq!(clip.clip_url.as_deref(), Some("https://clips.kick.com/c/playlist.m3u8"));
        let channel = clip.channel.as_ref().unwrap();
        assert_eq!((channel.slug.as_deref(), channel.is_verified), (Some("eddie"), Some(true)));
        let end: ChannelClipsResponse = serde_json::from_str::<WebClips>(r#"{"data":{"clips":[],"cursor":null}}"#).unwrap().into();
        assert!(end.clips.is_empty() && end.next_cursor.is_none());
        assert_eq!(web_clip_sort("view"), "views");
        assert_eq!(web_clip_sort("date"), "date");
    }

    #[test]
    fn social_urls() {
        assert_eq!(social_url("name", "https://instagram.com/").as_deref(), Some("https://instagram.com/name"));
        assert_eq!(social_url("name", "https://tiktok.com/").as_deref(), Some("https://tiktok.com/@name"));
        assert_eq!(social_url("@name", "https://tiktok.com/").as_deref(), Some("https://tiktok.com/@name"));
        assert_eq!(social_url("https://x.com/a", "https://twitter.com/").as_deref(), Some("https://x.com/a"));
        assert_eq!(social_url("  ", "https://twitter.com/"), None);
    }

    #[test]
    fn links_decode() {
        let links: Vec<ChannelLink> =
            serde_json::from_str(r#"[{"id":1,"title":"Shop","link":"https://a.b","order":"2","image":{"url":"u"}}]"#).unwrap();
        assert_eq!(links[0].order, Some(2));
        assert_eq!(links[0].image.as_ref().and_then(|i| i.url.as_deref()), Some("u"));
    }
}

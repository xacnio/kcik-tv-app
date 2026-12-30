//! Typed Kick calls: each sends one [`Endpoint`] and decodes it into [`crate::models`]. The combined
//! ones (following list, VODs with current ids, VOD playback) mirror Android's `ChannelRepository`.

use crate::endpoints::Endpoint;
use crate::error::{Error, Result};
use crate::http::HttpClient;
use crate::models::chat::ChatHistoryResponse;
use crate::models::item::{ChannelListData, followed_needing_detail, merge_following};
use crate::models::search::multi_search_body;
use crate::models::video::{stream_playback_body, with_current_video_ids};
use crate::models::*;
use serde::de::DeserializeOwned;
use std::sync::{Arc, RwLock};

/// `sort` values for [`LivestreamsQuery`].
pub mod sort {
    /// Kick's "recommended" order (the home page's featured row).
    pub const FEATURED: &str = "featured";
    pub const VIEWERS_DESC: &str = "viewer_count_desc";
    pub const VIEWERS_ASC: &str = "viewer_count_asc";
}

/// `sort`/`time` values for [`KickApi::channel_clips`].
pub mod clip_sort {
    pub const VIEWS: &str = "view";
    pub const DATE: &str = "date";
    pub const TIME_DAY: &str = "day";
    pub const TIME_WEEK: &str = "week";
    pub const TIME_MONTH: &str = "month";
    pub const TIME_ALL: &str = "all";
}

/// Filters for web.kick.com's live stream list.
#[derive(Debug, Clone, PartialEq)]
pub struct LivestreamsQuery {
    /// ISO 639-1 codes; empty for all languages.
    pub languages: Vec<String>,
    pub sort: String,
    /// The previous page's [`LiveStreamsResponse::next_cursor`].
    pub after: Option<String>,
    pub limit: i32,
    /// A subcategory id (`TopCategory::id`).
    pub category_id: Option<i64>,
}

impl Default for LivestreamsQuery {
    /// The app's defaults: all languages, most viewers first, 100 per page.
    fn default() -> Self {
        LivestreamsQuery { languages: Vec::new(), sort: sort::VIEWERS_DESC.into(), after: None, limit: 100, category_id: None }
    }
}

enum Http {
    Shared(Arc<HttpClient>),
    Static(&'static HttpClient),
}

pub struct KickApi {
    http: Http,
    token: RwLock<Option<String>>,
}

/// Printable ASCII only (what OkHttp accepts in a header), as the app cleans it.
fn clean_token(token: &str) -> String {
    let t = token.trim();
    let t = t.strip_prefix("Bearer ").unwrap_or(t);
    t.chars().filter(|c| ('!'..='~').contains(c)).collect()
}

/// [`HttpClient::mark_geo_blocked`]'s key for a category's slug.
pub(crate) fn category_slug_key(slug: &str) -> String {
    format!("category:{}", slug.to_ascii_lowercase())
}

impl KickApi {
    pub fn new(http: Arc<HttpClient>) -> Self {
        KickApi { http: Http::Shared(http), token: RwLock::new(None) }
    }

    /// For a client that also serves [`crate::chat::ChatClient`], which needs `'static`.
    pub fn with_static(http: &'static HttpClient) -> Self {
        KickApi { http: Http::Static(http), token: RwLock::new(None) }
    }

    pub fn http(&self) -> &HttpClient {
        match &self.http {
            Http::Shared(h) => h,
            Http::Static(h) => h,
        }
    }

    /// Accepts the token with or without `Bearer `; `None` signs out.
    pub fn set_token(&self, token: Option<String>) {
        *self.token.write().unwrap() = token.map(|t| clean_token(&t)).filter(|t| !t.is_empty());
    }

    /// The token without `Bearer `.
    pub fn token(&self) -> Option<String> {
        self.token.read().unwrap().clone()
    }

    /// `Bearer <token>`, as Kick wants the header.
    pub(crate) fn bearer(&self) -> Option<String> {
        self.token().map(|t| format!("Bearer {t}"))
    }

    pub(crate) fn require_bearer(&self) -> Result<String> {
        self.bearer().ok_or_else(|| Error::Config("not signed in".into()))
    }

    async fn call<T: DeserializeOwned>(&self, endpoint: Endpoint) -> Result<T> {
        self.http().send(endpoint.request()).await?.into_json()
    }


    /// web.kick.com live streams: home, browse, a category's streams.
    pub async fn livestreams(&self, query: &LivestreamsQuery) -> Result<LiveStreamsResponse> {
        let mut req = Endpoint::GetLivestreams {
            languages: (!query.languages.is_empty()).then(|| query.languages.clone()),
            sort: query.sort.clone(),
            after: query.after.clone(),
            limit: query.limit,
            category_id: query.category_id,
        }
        .request();
        // Kick answers a category it withholds here with an empty list, not a refusal.
        req.force_proxy = query.category_id.is_some_and(|id| self.http().is_geo_blocked(&format!("category:{id}")));
        self.http().send(req).await?.into_json()
    }

    pub async fn featured_livestreams(&self, languages: &[String], limit: i32, after: Option<String>) -> Result<LiveStreamsResponse> {
        let query = LivestreamsQuery { languages: languages.to_vec(), sort: sort::FEATURED.into(), after, limit, category_id: None };
        self.livestreams(&query).await
    }

    /// Live streams as cards, with the next page's cursor.
    pub async fn livestream_cards(&self, query: &LivestreamsQuery) -> Result<ChannelListData> {
        Ok(item::channel_list(&self.livestreams(query).await?))
    }

    pub async fn top_categories(&self) -> Result<Vec<TopCategory>> {
        self.call(Endpoint::GetTopCategories).await
    }

    /// A 1-based page of all subcategories, most viewers first.
    pub async fn subcategories(&self, limit: i32, page: i32) -> Result<SubcategoriesResponse> {
        self.call(Endpoint::GetSubcategories { limit, page }).await
    }

    /// A category Kick refuses here (gambling in some countries) is read through the proxy, and its
    /// live list and clips follow it there.
    pub async fn subcategory(&self, slug: &str) -> Result<TopCategory> {
        let http = self.http();
        let mut req = Endpoint::GetSubcategoryDetails { slug: slug.into() }.request();
        req.force_proxy = http.is_geo_blocked(&category_slug_key(slug));
        let (reply, refused) = http.send_reporting(req).await?;
        let category: TopCategory = reply.into_json()?;
        if refused || http.is_geo_blocked(&category_slug_key(slug)) {
            http.mark_geo_blocked(category_slug_key(slug));
            http.mark_geo_blocked(category_slug_key(&category.slug));
            http.mark_geo_blocked(format!("category:{}", category.id));
        }
        Ok(category)
    }


    /// The channel page (with the token, `following` is filled in).
    pub async fn channel(&self, slug: &str) -> Result<ChannelDetail> {
        self.call(Endpoint::GetChannel { slug: slug.into(), token: self.bearer() }).await
    }

    /// `following` comes from `api/v2/channels/{slug}/me`: the channel's own field isn't filled in reliably.
    pub async fn channel_with_following(&self, slug: &str) -> Result<ChannelDetail> {
        if self.token().is_none() {
            return self.channel(slug).await;
        }
        let (detail, me) = futures_util::future::join(self.channel(slug), self.channel_me(slug)).await;
        let mut detail = detail?;
        match me {
            Ok(me) => detail.following = Some(me.is_following),
            Err(e) => log::debug!("channel {slug}/me: {e}"),
        }
        Ok(detail)
    }

    /// The current livestream (with its thumbnail and playback URL), none when offline.
    pub async fn channel_livestream(&self, slug: &str) -> Result<Option<LivestreamResponse>> {
        let wrapper: LivestreamResponseWrapper = self.call(Endpoint::GetChannelLivestream { slug: slug.into() }).await?;
        Ok(wrapper.data)
    }

    /// Whether Kick withholds the channel (403 "blocked in your country") or its stream (web.kick.com 451)
    /// from this region. Asked directly, never through the proxy.
    pub async fn region_restricted(&self, slug: &str) -> Result<bool> {
        let slug = urlencoding::encode(slug);
        let timeout = std::time::Duration::from_secs(8);
        // The channel itself: a region-blocked one is refused with "blocked in your country", live or not.
        let url = format!("{}api/v2/channels/{}", crate::http::KICK_BASE, slug);
        let reply = self.http().send(crate::http::Request::get(url).direct().timeout(timeout)).await?;
        match reply.status {
            451 => return Ok(true),
            403 if crate::error::region_block_body(&reply.body) => return Ok(true),
            s if (200..300).contains(&s) => {}
            status => return Err(Error::Status { status, body: reply.body }),
        }
        // Only the stream withheld: kick.com's player asks this and shows its notice on a 451.
        let url = format!("{}api/v1/channels/{}/livestream", crate::http::WEB_BASE, slug);
        let reply = self.http().send(crate::http::Request::get(url).direct().timeout(timeout)).await?;
        match reply.status {
            451 => Ok(true),
            s if (200..300).contains(&s) => Ok(false),
            status => Err(Error::Status { status, body: reply.body }),
        }
    }

    /// Answered even where the channel is region-blocked; returns the lasting files.kick.com address
    /// instead of the expiring signed S3 one.
    pub async fn user_profile_pic(&self, slug: &str) -> Result<Option<String>> {
        let url = format!("{}api/v1/users/{}", crate::http::KICK_BASE, urlencoding::encode(slug));
        let user: serde_json::Value = self.http().send(crate::http::Request::get(url)).await?.into_json()?;
        Ok(user.get("profilepic").and_then(|p| p.as_str()).filter(|p| !p.is_empty()).map(lasting_file_url))
    }

    /// The channel's past broadcasts (legacy list, newest first).
    pub async fn channel_videos(&self, slug: &str) -> Result<Vec<ListChannelVideo>> {
        self.call(Endpoint::GetChannelVideos { slug: slug.into() }).await
    }

    /// web.kick.com's video list: current ids and a frame per broadcast.
    pub async fn web_channel_videos(&self, channel_id: i64) -> Result<WebChannelVideosResponse> {
        self.call(Endpoint::GetChannelVideoIds { channel_id }).await
    }

    /// [`Self::channel_videos`] with current ids and thumbnails from web.kick.com; the legacy list
    /// unchanged if that call fails.
    pub async fn channel_videos_current(&self, slug: &str) -> Result<Vec<ListChannelVideo>> {
        let videos = self.channel_videos(slug).await?;
        let Some(channel_id) = videos.iter().find_map(|v| v.channel_id) else { return Ok(videos) };
        match self.web_channel_videos(channel_id).await {
            Ok(web) => Ok(with_current_video_ids(videos, &web.data)),
            Err(e) => {
                log::warn!("current video ids unavailable: {e}");
                Ok(videos)
            }
        }
    }

    /// The signed playback URLs of a video (UUIDv7 id).
    pub async fn stream_playback(&self, video_id: &str) -> Result<StreamPlaybackResponse> {
        self.call(Endpoint::GetStreamPlayback { video_id: video_id.trim().into(), body: stream_playback_body() }).await
    }

    /// Signed HLS manifest of the VOD, or with `prefer_dvr` the DVR of a stream still live.
    /// Expires in about an hour: resolve again rather than store.
    pub async fn video_playback_url(&self, video_id: &str, prefer_dvr: bool) -> Result<String> {
        let reply = self.stream_playback(video_id).await?;
        reply.url(prefer_dvr).map(str::to_string).ok_or_else(|| Error::Other(format!("no playback URL for video {video_id}")))
    }

    /// A page of the channel's clips; `sort` and `time` from [`clip_sort`].
    pub async fn channel_clips(&self, slug: &str, cursor: Option<String>, sort: &str, time: &str) -> Result<ChannelClipsResponse> {
        self.call(Endpoint::GetChannelClips { slug: slug.into(), cursor, sort: sort.into(), time: time.into() }).await
    }


    /// Takes the *channel* id despite the path's name; newest page first, older via [`ChatHistoryResponse::cursor`].
    pub async fn chat_history(&self, channel_id: i64, cursor: Option<String>) -> Result<ChatHistoryResponse> {
        self.call(Endpoint::GetChatHistory { chatroom_id: channel_id, cursor, start_time: None }).await
    }

    /// VOD chat replay from `start_time` (as [`crate::format::to_iso_string`] writes it).
    pub async fn chat_history_at(&self, channel_id: i64, start_time: &str, cursor: Option<String>) -> Result<ChatHistoryResponse> {
        self.call(Endpoint::GetChatHistory { chatroom_id: channel_id, cursor, start_time: Some(start_time.into()) }).await
    }

    /// With the token, also the emotes of channels the user is subscribed to.
    pub async fn emotes(&self, slug: &str) -> Result<Vec<EmoteCategory>> {
        self.call(Endpoint::GetEmotes { slug: slug.into(), token: self.bearer() }).await
    }


    /// Channels, categories and tags matching `query`.
    pub async fn search(&self, query: &str) -> Result<MultiSearchResponse> {
        // search.kick.com limits bursts (typing); a short wait usually clears it.
        let mut tries = 0;
        loop {
            let reply = self.http().send(Endpoint::MultiSearch { body: multi_search_body(query) }.request()).await?;
            if reply.status == 429 && tries < 2 {
                tries += 1;
                let secs = reply.header("retry-after").and_then(|s| s.trim().parse::<u64>().ok()).unwrap_or(tries).clamp(1, 4);
                tokio::time::sleep(std::time::Duration::from_secs(secs)).await;
                continue;
            }
            return reply.into_json();
        }
    }

    /// Adds the channel pictures the hits lack from kick.com's own search (it answers for region-blocked
    /// channels too); without it the items come as they are.
    pub async fn search_items(&self, query: &str) -> Result<Vec<SearchResultItem>> {
        let legacy = async {
            let request = crate::http::Request::get(format!("{}api/search", crate::http::KICK_BASE)).query("searched_word", query);
            match self.http().send(request).await.and_then(|r| r.into_json::<serde_json::Value>()) {
                Ok(answer) => crate::models::search::legacy_search_pictures(&answer),
                Err(e) => {
                    log::debug!("kick.com search for pictures: {e}");
                    Default::default()
                }
            }
        };
        let (search, pictures) = tokio::join!(self.search(query), legacy);
        Ok(crate::models::search::with_pictures(search?.items(), &pictures))
    }

    /// Categories by name (the stream-info category picker).
    pub async fn search_categories(&self, query: &str) -> Result<CategorySearchResponse> {
        self.call(Endpoint::SearchCategories { query: query.into(), query_by: "name".into() }).await
    }

    // Following: needs the token.

    /// The v2 following page: live and offline channels, paged.
    pub async fn followed_page(&self, cursor: Option<i32>) -> Result<FollowedChannelsResponse> {
        self.call(Endpoint::GetFollowingLiveStreams { token: self.require_bearer()?, cursor }).await
    }

    /// The v1 list: followed channels that are live, with thumbnails.
    pub async fn followed_live(&self) -> Result<Vec<LiveStreamItem>> {
        self.call(Endpoint::GetFollowingLiveStreamsV1 { token: self.require_bearer()? }).await
    }

    /// v1 (first page only) and v2 merged ([`item::merge_following`]), filling in live channels v2 sent
    /// without a title. `after` is the previous `next_cursor`. Fails only when both lists do.
    pub async fn following(&self, after: Option<&str>) -> Result<ChannelListData> {
        self.require_bearer()?;
        let first_page = after.is_none();
        let cursor = after.and_then(|a| a.parse::<i32>().ok());
        let v1 = async {
            if first_page { Some(self.followed_live().await) } else { None }
        };
        let (v1, v2) = tokio::join!(v1, self.followed_page(cursor));
        let (v1, v2) = match (v1, v2) {
            (v1, Ok(v2)) => {
                let v1 = match v1 {
                    Some(Ok(list)) => list,
                    Some(Err(e)) => {
                        log::warn!("following v1: {e}");
                        Vec::new()
                    }
                    None => Vec::new(),
                };
                (v1, v2)
            }
            (Some(Ok(v1)), Err(e)) => {
                log::warn!("following v2: {e}");
                (v1, FollowedChannelsResponse::default())
            }
            (_, Err(e)) => return Err(e),
        };
        let slugs = followed_needing_detail(&v1, &v2);
        let details: Vec<ChannelDetail> =
            futures_util::future::join_all(slugs.iter().map(|s| self.channel(s))).await.into_iter().filter_map(|r| r.ok()).collect();
        Ok(merge_following(&v1, &v2, &details, first_page))
    }
}

/// files.kick.com's lasting address for an expiring signed S3 picture URL (same path, no query).
pub(crate) fn lasting_file_url(url: &str) -> String {
    match url.find("/images/") {
        Some(at) if url.contains("amazonaws.com") => {
            let path = &url[at..];
            let path = path.split('?').next().unwrap_or(path);
            format!("https://files.kick.com{path}")
        }
        _ => url.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_picture_address_becomes_the_lasting_one() {
        let signed = "https://kick-files-prod.s3.us-west-2.amazonaws.com/images/user/1/profile_image/conversion/a-fullsize.webp?X-Amz-Expires=1200&X-Amz-Signature=x";
        assert_eq!(lasting_file_url(signed), "https://files.kick.com/images/user/1/profile_image/conversion/a-fullsize.webp");
        let plain = "https://files.kick.com/images/user/1/a.webp";
        assert_eq!(lasting_file_url(plain), plain);
    }

    #[test]
    fn token_is_cleaned_and_prefixed_once() {
        let api = KickApi::new(Arc::new(HttpClient::new()));
        assert_eq!(api.bearer(), None);
        assert!(matches!(api.require_bearer(), Err(Error::Config(_))));
        api.set_token(Some(" Bearer abc|def\n\u{200b} ".into()));
        assert_eq!(api.token().as_deref(), Some("abc|def"));
        assert_eq!(api.bearer().as_deref(), Some("Bearer abc|def"));
        api.set_token(Some("   ".into()));
        assert_eq!(api.token(), None);
    }
}

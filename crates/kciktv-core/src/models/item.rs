//! [`ChannelItem`]: the one card model every stream list (home, browse, following, a
//! category) is turned into, as the Android app's `ChannelItem` does, and the following-list
//! merge.

use super::channel::{ChannelDetail, DEFAULT_OFFLINE_BANNER_URL};
use super::livestreams::{FollowedChannelItem, FollowedChannelsResponse, LiveStreamItem};
use crate::format::{best_image_url, default_avatar_url, parse_iso_millis};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ChannelItem {
    /// The channel id (the slug when the source has none).
    pub id: String,
    pub slug: String,
    pub username: String,
    pub title: Option<String>,
    pub viewer_count: i64,
    pub thumbnail_url: Option<String>,
    pub profile_pic_url: Option<String>,
    /// Only from the channel detail; lists don't carry it.
    pub playback_url: Option<String>,
    pub category_name: Option<String>,
    pub category_slug: Option<String>,
    pub category_id: Option<i64>,
    pub language: Option<String>,
    pub is_live: bool,
    pub is_mature: bool,
    pub verified: bool,
    pub offline_banner_url: Option<String>,
    pub start_time_ms: Option<i64>,
    pub tags: Vec<String>,
    pub livestream_id: Option<i64>,
    pub livestream_slug: Option<String>,
    pub chatroom_id: Option<i64>,
}

/// A page of cards and the cursor for the next one.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ChannelListData {
    pub channels: Vec<ChannelItem>,
    pub next_cursor: Option<String>,
}

impl From<&LiveStreamItem> for ChannelItem {
    fn from(item: &LiveStreamItem) -> Self {
        let ch = item.channel.as_ref();
        let cat = item.primary_category();
        ChannelItem {
            id: ch.map(|c| c.id.to_string()).filter(|id| id != "0").unwrap_or_else(|| item.id.clone()),
            slug: ch.map(|c| c.slug.clone()).unwrap_or_default(),
            username: ch.and_then(|c| c.display_name()).unwrap_or("").to_string(),
            title: item.display_title().map(str::to_string),
            viewer_count: item.viewer_count(),
            thumbnail_url: item.thumbnail.as_ref().and_then(|t| best_image_url(t.src.as_deref(), t.srcset.as_deref())),
            profile_pic_url: ch.and_then(|c| c.picture()).map(str::to_string),
            playback_url: None,
            category_name: cat.map(|c| c.name.clone()),
            category_slug: cat.map(|c| c.slug.clone()),
            category_id: cat.map(|c| c.id),
            language: item.language.clone(),
            is_live: true,
            is_mature: item.is_mature.unwrap_or(false),
            verified: ch.and_then(|c| c.verified).unwrap_or(false),
            offline_banner_url: None,
            start_time_ms: item.start_time.as_deref().and_then(parse_iso_millis),
            tags: item.tags.clone(),
            livestream_id: item.id.parse().ok(),
            livestream_slug: None,
            chatroom_id: None,
        }
    }
}

impl From<&FollowedChannelItem> for ChannelItem {
    fn from(item: &FollowedChannelItem) -> Self {
        ChannelItem {
            id: item.channel_slug.clone(),
            slug: item.channel_slug.clone(),
            username: item.user_username.clone(),
            title: item.session_title.clone(),
            viewer_count: item.viewer_count,
            thumbnail_url: item.banner_picture.clone(),
            profile_pic_url: item.profile_picture.clone(),
            is_live: item.is_live,
            category_name: item.category_name.clone(),
            ..Default::default()
        }
    }
}

impl From<&ChannelDetail> for ChannelItem {
    fn from(d: &ChannelDetail) -> Self {
        let ls = d.livestream.as_ref();
        let cat = ls.and_then(|l| l.categories.first()).or(d.recent_categories.first());
        let thumb = ls
            .and_then(|l| l.thumbnail.as_ref())
            .and_then(|t| best_image_url(t.src.as_deref(), t.srcset.as_deref()))
            .or_else(|| d.banner_image.as_ref().and_then(|b| best_image_url(b.src.as_deref(), b.srcset.as_deref())));
        ChannelItem {
            id: d.id.to_string(),
            slug: d.slug.clone(),
            username: d.user.as_ref().and_then(|u| u.username.clone()).unwrap_or_default(),
            title: ls.and_then(|l| l.session_title.clone()),
            viewer_count: ls.and_then(|l| l.viewer_count).unwrap_or(0),
            thumbnail_url: thumb,
            profile_pic_url: d.user.as_ref().and_then(|u| u.profile_pic.clone()),
            playback_url: d.playback_url.clone(),
            category_name: cat.map(|c| c.name.clone()),
            category_slug: cat.map(|c| c.slug.clone()),
            category_id: cat.map(|c| c.id),
            language: ls.and_then(|l| l.lang_iso.clone()),
            is_live: ls.and_then(|l| l.is_live).unwrap_or(false),
            is_mature: false,
            verified: d.verified.unwrap_or(false),
            offline_banner_url: Some(
                d.offline_banner_image
                    .as_ref()
                    .and_then(|b| best_image_url(b.src.as_deref(), b.srcset.as_deref()))
                    .unwrap_or_else(|| DEFAULT_OFFLINE_BANNER_URL.to_string()),
            ),
            start_time_ms: ls.and_then(|l| l.start_time.as_deref()).and_then(parse_iso_millis),
            tags: ls.map(|l| l.tags.clone()).unwrap_or_default(),
            livestream_id: ls.map(|l| l.id).filter(|id| *id != 0),
            livestream_slug: ls.and_then(|l| l.slug.clone()),
            chatroom_id: d.chatroom_id(),
        }
    }
}

impl ChannelItem {
    pub fn effective_profile_pic_url(&self) -> String {
        match self.profile_pic_url.as_deref().filter(|p| !p.is_empty()) {
            Some(p) => p.to_string(),
            None => default_avatar_url(&self.username),
        }
    }
    pub fn effective_offline_banner_url(&self) -> String {
        self.offline_banner_url.clone().filter(|u| !u.is_empty()).unwrap_or_else(|| DEFAULT_OFFLINE_BANNER_URL.to_string())
    }
}

/// Turns a live-streams page into cards.
pub fn channel_list(resp: &super::LiveStreamsResponse) -> ChannelListData {
    ChannelListData {
        channels: resp.livestreams().iter().map(ChannelItem::from).collect(),
        next_cursor: resp.next_cursor().map(str::to_string),
    }
}

/// Live v2 followed channels without a title; their channel detail is fetched and used instead.
pub fn followed_needing_detail<'a>(v1_live: &[LiveStreamItem], v2: &'a FollowedChannelsResponse) -> Vec<&'a str> {
    v2.channels
        .iter()
        .filter(|c| !v1_live.iter().any(|l| l.channel.as_ref().is_some_and(|ch| ch.slug == c.channel_slug)))
        .filter(|c| c.is_live && c.session_title.as_deref().is_none_or(|t| t.trim().is_empty()))
        .map(|c| c.channel_slug.as_str())
        .collect()
}

/// v1 live channels first (they have thumbnails), then v2's others, untitled live ones replaced by `details`.
/// `first_page` sorts live first, then by viewers; later pages keep v2's order.
pub fn merge_following(
    v1_live: &[LiveStreamItem],
    v2: &FollowedChannelsResponse,
    details: &[ChannelDetail],
    first_page: bool,
) -> ChannelListData {
    let mut out: Vec<ChannelItem> = v1_live.iter().map(ChannelItem::from).collect();
    for item in &v2.channels {
        if out.iter().any(|c| c.slug == item.channel_slug) {
            continue;
        }
        let mut card = ChannelItem::from(item);
        if item.is_live
            && item.session_title.as_deref().is_none_or(|t| t.trim().is_empty())
            && let Some(d) = details.iter().find(|d| d.slug.eq_ignore_ascii_case(&item.channel_slug))
        {
            card = ChannelItem::from(d);
        }
        if !card.is_live && card.thumbnail_url.is_none() {
            card.thumbnail_url = item.banner_picture.clone();
        }
        out.push(card);
    }
    if first_page {
        // Stable, like Kotlin's sortedWith.
        out.sort_by(|a, b| b.is_live.cmp(&a.is_live).then(b.viewer_count.cmp(&a.viewer_count)));
    }
    ChannelListData { channels: out, next_cursor: v2.next_cursor.map(|c| c.to_string()) }
}

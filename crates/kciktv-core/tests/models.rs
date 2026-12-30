//! Decodes real responses captured from Kick's unauthenticated endpoints (see
//! `tests/fixtures`, refreshed with curl or `examples/api_probe.rs`).

use kciktv_core::models::item::{ChannelItem, channel_list, merge_following};
use kciktv_core::models::video::with_current_video_ids;
use kciktv_core::models::*;
use kciktv_core::chat::ContentPart;

fn decode<T: serde::de::DeserializeOwned>(json: &str) -> T {
    serde_json::from_str(json).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn livestreams_list() {
    let r: LiveStreamsResponse = decode(include_str!("fixtures/livestreams.json"));
    assert_eq!(r.livestreams().len(), 12);
    assert_eq!(r.next_cursor(), Some("eyJvIjoxMn0"));
    for s in r.livestreams() {
        assert!(!s.id.is_empty());
        let ch = s.channel.as_ref().expect("channel");
        assert!(ch.id > 0 && !ch.slug.is_empty() && ch.display_name().is_some());
        assert!(s.viewer_count() > 0);
        assert!(s.primary_category().is_some_and(|c| c.id > 0 && !c.name.is_empty()));
        assert!(s.thumbnail.as_ref().and_then(|t| t.best()).is_some());
        assert!(s.start_time.as_deref().and_then(kciktv_core::format::parse_iso_millis).is_some());
    }
    let cards = channel_list(&r);
    assert_eq!(cards.channels.len(), 12);
    let first = &cards.channels[0];
    assert!(first.is_live && first.thumbnail_url.as_deref().unwrap().contains("height=160"), "{first:?}");
    assert!(first.start_time_ms.is_some() && first.category_name.is_some());
    // web.kick.com livestream ids are UUIDs, so there is no numeric livestream id here.
    assert_eq!(first.livestream_id, None);

    let featured: LiveStreamsResponse = decode(include_str!("fixtures/livestreams_featured.json"));
    assert_eq!(featured.livestreams().len(), 6);
    assert!(featured.livestreams().iter().all(|s| s.language.as_deref() == Some("en")));
}

#[test]
fn channel_detail_live() {
    let c: ChannelDetail = decode(include_str!("fixtures/channel_eddie.json"));
    assert_eq!((c.id, c.user_id, c.slug.as_str()), (668, Some(676), "eddie"));
    assert_eq!(c.chatroom_id(), Some(668));
    // Sent as a string.
    assert_eq!(c.followers_count, Some(2_074_395));
    assert!(c.playback_url.as_deref().is_some_and(|u| u.contains(".m3u8")));
    assert_eq!(c.username(), "Eddie");
    assert!(c.is_live());
    let ls = c.livestream.as_ref().unwrap();
    assert_eq!(ls.id, 145_522_588);
    assert_eq!(ls.lang_iso.as_deref(), Some("en"));
    assert_eq!(ls.categories[0].name, "Just Chatting");
    assert_eq!(ls.categories[0].category.as_ref().map(|p| p.slug.as_str()), Some("irl"));
    let room = c.chatroom.as_ref().unwrap();
    assert_eq!(room.slow_mode, Some(false));
    assert!(room.message_interval.is_some());
    assert_eq!(c.subscriber_badges.len(), 9);
    let badges = c.subscriber_badge_urls();
    assert!(badges.windows(2).all(|w| w[0].0 <= w[1].0));
    assert_eq!(c.subscriber_badge_for(badges[0].0), Some(badges[0].1.clone()));
    assert_eq!(c.subscriber_badge_for(1000), badges.last().map(|b| b.1.clone()));
    assert!(!c.recent_categories.is_empty());
    assert!(c.effective_profile_pic_url().starts_with("https://files.kick.com/"));

    let card = ChannelItem::from(&c);
    assert_eq!((card.id.as_str(), card.chatroom_id, card.livestream_id), ("668", Some(668), Some(145_522_588)));
    assert!(card.is_live && card.playback_url.is_some() && card.start_time_ms.is_some());
    assert_eq!(card.category_name.as_deref(), Some("Just Chatting"));
}

#[test]
fn channel_detail_other_and_offline() {
    let c: ChannelDetail = decode(include_str!("fixtures/channel_live.json"));
    assert_eq!((c.id, c.chatroom_id()), (26_869_410, Some(26_581_095)));
    assert!(c.offline_banner_image.as_ref().and_then(|b| b.best()).is_some());
    assert!(c.effective_offline_banner_url().contains("offline_banner"));

    let off: ChannelDetail = decode(include_str!("fixtures/channel_offline.json"));
    assert!(!off.is_live() && off.livestream.is_none());
    assert_eq!(off.followers_count, Some(783_845));
    let card = ChannelItem::from(&off);
    assert!(!card.is_live && card.livestream_id.is_none() && card.offline_banner_url.is_some());
}

#[test]
fn channel_livestream() {
    let w: LivestreamResponseWrapper = decode(include_str!("fixtures/channel_livestream_eddie.json"));
    let l = w.data.expect("live");
    assert_eq!(l.id, 145_522_588);
    assert!(l.viewers.unwrap_or(0) > 0);
    assert!(l.playback_url.is_some() && l.thumbnail.as_ref().and_then(|t| t.src.as_ref()).is_some());
    let cat = l.category.as_ref().unwrap();
    assert_eq!(cat.name, "Just Chatting");
    assert_eq!(cat.category.as_ref().map(|p| p.slug.as_str()), Some("irl"));
    assert_eq!(kciktv_core::format::parse_iso_millis(l.created_at.as_deref().unwrap()).map(|ms| ms % 1000), Some(0));

    let w: LivestreamResponseWrapper = decode(include_str!("fixtures/channel_livestream.json"));
    assert!(w.data.is_some());
    let off: LivestreamResponseWrapper = decode(include_str!("fixtures/channel_livestream_offline.json"));
    assert!(off.data.is_none());
}

#[test]
fn channel_videos_and_current_ids() {
    let videos: Vec<ListChannelVideo> = decode(include_str!("fixtures/channel_videos.json"));
    assert_eq!(videos.len(), 19);
    let v = &videos[1];
    assert_eq!(v.channel_id, Some(668));
    assert_eq!(v.duration, Some(38_490_000));
    assert!(v.uuid().is_some() && v.live_stream_id().is_some());
    assert!(!v.categories.is_empty());
    // Every legacy item carries the channel's current thumbnail.
    assert!(videos.iter().all(|v| v.thumbnail.as_ref().and_then(|t| t.src.as_deref()) == videos[0].thumbnail.as_ref().and_then(|t| t.src.as_deref())));

    let web: WebChannelVideosResponse = decode(include_str!("fixtures/web_channel_videos.json"));
    assert_eq!(web.data.len(), 19);
    assert_eq!(web.data[1].duration, Some(38_490));
    assert!(web.data[1].thumbnail.as_ref().and_then(|t| t.src.as_deref()).is_some_and(|s| s.contains("/thumbnails/")));

    let merged = with_current_video_ids(videos.clone(), &web.data);
    assert_eq!(merged.len(), videos.len());
    let matched = merged.iter().filter(|v| v.thumbnail.as_ref().and_then(|t| t.src.as_deref()).is_some_and(|s| s.contains("/videos/"))).count();
    assert!(matched >= 15, "only {matched} matched on start time");
    assert_eq!(merged[1].uuid(), web.data[1].id.as_deref());
}

#[test]
fn stream_playback() {
    let r: StreamPlaybackResponse = decode(include_str!("fixtures/stream_playback.json"));
    assert!(r.url(false).is_some_and(|u| u.contains("web.kick.com/api/v1/stream/")));
    // No DVR for a finished stream: falls back to the VOD.
    assert_eq!(r.url(true), r.url(false));
    let s = r.video_session.as_ref().unwrap();
    assert_eq!(s.video_duration_seconds, Some(38_490));
    assert_eq!(s.stream_status.as_deref(), Some("vod"));
    assert_eq!(s.video_id.as_deref().and_then(kciktv_core::format::uuid_v7_timestamp_ms).map(kciktv_core::format::to_iso_string).as_deref(), Some("2026-12-22T21:06:37Z"));
}

#[test]
fn channel_clips() {
    let r: ChannelClipsResponse = decode(include_str!("fixtures/channel_clips.json"));
    assert_eq!(r.clips.len(), 19);
    assert!(r.next_cursor.as_deref().is_some_and(|c| c.starts_with('{')));
    let c = &r.clips[0];
    assert_eq!(c.id, "clip_01H811MXG4FBR62FXPE1AXABDH");
    // Strings on the wire.
    assert_eq!(c.livestream_id, Some(12_271_000));
    assert_eq!(c.category_id, Some(15));
    assert!(c.view_count() > 0 && c.duration.unwrap_or(0) > 0);
    assert!(c.clip_url.is_some() && c.thumbnail_url.is_some());
    assert_eq!(c.channel.as_ref().and_then(|ch| ch.slug.as_deref()), Some("eddie"));
    assert!(c.creator.as_ref().and_then(|cr| cr.username.as_deref()).is_some());
    assert_eq!(c.category.as_ref().and_then(|cat| cat.parent_category.as_deref()), Some("irl"));
    assert_eq!(c.started_at.as_deref().and_then(kciktv_core::format::parse_iso_millis), None);
}

#[test]
fn categories() {
    let top: Vec<TopCategory> = decode(include_str!("fixtures/top_categories.json"));
    assert_eq!(top.len(), 11);
    assert!(top.iter().all(|c| c.id > 0 && !c.slug.is_empty() && c.banner_url().is_some() && c.parent_category.is_some()));

    let page: SubcategoriesResponse = decode(include_str!("fixtures/subcategories.json"));
    assert_eq!((page.current_page, page.data.len(), page.per_page), (1, 8, Some(8)));
    assert!(page.has_next_page());
    assert!(page.data.iter().all(|c| c.banner_url().is_some()));

    let one: TopCategory = decode(include_str!("fixtures/subcategory.json"));
    assert_eq!(one.slug, "just-chatting");
    assert!(one.followers_count.unwrap_or(0) > 1_000_000);
}

#[test]
fn emotes() {
    let cats: Vec<EmoteCategory> = decode(include_str!("fixtures/emotes.json"));
    assert_eq!(cats.len(), 3);
    assert!(cats[0].is_channel_emotes());
    assert_eq!(cats[0].id, Some(FlexId::Num(26_869_410)));
    assert_eq!(cats[0].display_name(), "Absi");
    assert_eq!(cats[0].emotes.len(), 87);
    assert!(cats[1].is_global() && cats[1].id == Some(FlexId::Str("Global".into())));
    assert!(cats[2].is_emoji());
    let e = &cats[0].emotes[0];
    assert_eq!(e.image_url(), format!("https://files.kick.com/emotes/{}/fullsize", e.id));
    assert_eq!(e.tag(), format!("[emote:{}:{}]", e.id, e.name));
}

#[test]
fn search() {
    let r: MultiSearchResponse = decode(include_str!("fixtures/search.json"));
    let items = r.items();
    assert_eq!(items.len(), 10);
    assert!(matches!(&items[0], SearchResultItem::Channel { slug, .. } if slug == "eddie"));

    let r: MultiSearchResponse = decode(include_str!("fixtures/search_mixed.json"));
    let items = r.items();
    assert_eq!(items.iter().filter(|i| matches!(i, SearchResultItem::Channel { .. })).count(), 5);
    let cats: Vec<_> = items.iter().filter(|i| matches!(i, SearchResultItem::Category { .. })).collect();
    assert_eq!(cats.len(), 5);
    assert!(matches!(cats[0], SearchResultItem::Category { image_url: Some(_), .. }));
}

#[test]
fn chat_history() {
    let h: ChatHistoryResponse = decode(include_str!("fixtures/chat_history.json"));
    assert_eq!(h.raw_messages().len(), 25);
    assert_eq!(h.cursor(), Some("1798164667553497"));
    let msgs = h.messages();
    assert_eq!(msgs.len(), 25);
    assert!(msgs.windows(2).all(|w| w[0].created_at_ms() <= w[1].created_at_ms()), "oldest first");
    for m in &msgs {
        assert!(m.chatroom_id.is_some() && m.sender.as_ref().and_then(|s| s.username.as_deref()).is_some());
    }
    // metadata arrives as a JSON string.
    assert!(msgs.iter().any(|m| m.message_ref().is_some()));
    let reply = msgs.iter().find(|m| m.kind() == MessageKind::Reply).expect("a reply");
    let to = reply.reply().unwrap();
    assert_eq!(to.sender.as_ref().and_then(|s| s.username.as_deref()), Some("Nanussh"));
    assert!(to.message_id.is_some() && to.content.is_some());
    // Emotes and identity.
    let emote_msg = msgs.iter().find(|m| m.content.contains("[emote:")).expect("an emote");
    assert!(emote_msg.parts().iter().any(|p| matches!(p, ContentPart::Emote { .. })));
    assert!(msgs.iter().any(|m| m.sender.as_ref().is_some_and(|s| s.color().is_some() && !s.badges_v2().is_empty())));
    let pinned = h.pinned_message().expect("pinned");
    assert_eq!(pinned.pinned_by.as_ref().and_then(|s| s.username.as_deref()), Some("ii_AYMEN_ii"));
    let pm = pinned.message.as_ref().unwrap();
    assert!(pm.metadata.is_none(), "empty-string metadata is none");
    assert_eq!(pm.sender.as_ref().unwrap().badges()[0].badge_type, "moderator");
}

#[test]
fn following_merge() {
    let v1: LiveStreamsResponse = decode(include_str!("fixtures/livestreams.json"));
    let v1 = &v1.livestreams()[..2];
    let v2: FollowedChannelsResponse = decode(
        r#"{"nextCursor":2,"channels":[
            {"is_live":true,"channel_slug":"SLUG0","user_username":"dup","viewer_count":1,"session_title":"t"},
            {"is_live":false,"channel_slug":"off","user_username":"Off","banner_picture":"https://b/off.webp","session_title":null},
            {"is_live":true,"channel_slug":"eddie","user_username":"Eddie","viewer_count":5,"session_title":""},
            {"is_live":true,"channel_slug":"small","user_username":"Small","viewer_count":3,"session_title":"hi"}
        ]}"#
        .replace("SLUG0", &v1[0].channel.as_ref().unwrap().slug)
        .as_str(),
    );
    let detail: ChannelDetail = decode(include_str!("fixtures/channel_eddie.json"));
    let merged = merge_following(v1, &v2, std::slice::from_ref(&detail), true);
    let slugs: Vec<&str> = merged.channels.iter().map(|c| c.slug.as_str()).collect();
    // No duplicate from v1, live first by viewers (eddie via its detail), offline last.
    assert_eq!(slugs.len(), 5);
    assert_eq!(slugs.last(), Some(&"off"));
    assert_eq!(merged.channels.last().unwrap().thumbnail_url.as_deref(), Some("https://b/off.webp"));
    let live: Vec<i64> = merged.channels.iter().filter(|c| c.is_live).map(|c| c.viewer_count).collect();
    assert!(live.windows(2).all(|w| w[0] >= w[1]));
    let x = merged.channels.iter().find(|c| c.slug == "eddie").unwrap();
    assert_eq!(x.chatroom_id, Some(668));
    assert_eq!(merged.next_cursor.as_deref(), Some("2"));
    // A later page keeps v2's order.
    let later = merge_following(&[], &v2, &[], false);
    assert_eq!(later.channels[0].slug, v1[0].channel.as_ref().unwrap().slug);
}

//! Live check: calls every unauthenticated [`KickApi`] method and prints a line of what came back.
//! cargo run -p kciktv-core --example api_probe -- [channel slug]

use kciktv_core::api::{LivestreamsQuery, clip_sort};
use kciktv_core::format::{format_duration_ms, format_viewer_count};
use kciktv_core::models::MessageKind;
use kciktv_core::{HttpClient, KickApi};
use std::sync::Arc;

fn report<T>(name: &str, r: kciktv_core::Result<T>, line: impl FnOnce(&T) -> String) -> Option<T> {
    match r {
        Ok(v) => {
            println!("{name:<24} ok   {}", line(&v));
            Some(v)
        }
        Err(e) => {
            println!("{name:<24} ERR  {e}");
            None
        }
    }
}

#[tokio::main]
async fn main() {
    let slug = std::env::args().nth(1).unwrap_or_else(|| "eddie".into());
    let http = Arc::new(HttpClient::new());
    let api = KickApi::new(http);

    let home = report("livestreams", api.livestream_cards(&LivestreamsQuery { limit: 5, ..Default::default() }).await, |l| {
        let first = l.channels.first().map(|c| format!("{} ({})", c.slug, format_viewer_count(c.viewer_count))).unwrap_or_default();
        format!("{} streams, top {first}, next {:?}", l.channels.len(), l.next_cursor)
    });
    report("featured", api.featured_livestreams(&["en".into()], 4, None).await, |r| {
        format!("{} streams: {:?}", r.livestreams().len(), r.livestreams().iter().filter_map(|s| s.channel.as_ref().map(|c| c.slug.clone())).collect::<Vec<_>>())
    });
    report("top_categories", api.top_categories().await, |c| format!("{}: {:?}", c.len(), c.iter().take(3).map(|c| &c.name).collect::<Vec<_>>()));
    report("subcategories", api.subcategories(4, 1).await, |p| format!("page {} of {:?}, {} items", p.current_page, p.last_page, p.data.len()));
    report("subcategory", api.subcategory("just-chatting").await, |c| format!("{} viewers, {:?} followers", c.viewers, c.followers_count));

    let Some(channel) = report("channel", api.channel(&slug).await, |c| {
        format!("id {} chatroom {:?} live {} followers {:?}", c.id, c.chatroom_id(), c.is_live(), c.followers_count)
    }) else {
        return;
    };
    report("channel_livestream", api.channel_livestream(&slug).await, |l| match l {
        Some(l) => format!("{} viewers, {:?}", l.viewers.unwrap_or(0), l.session_title),
        None => "offline".into(),
    });
    let videos = report("channel_videos_current", api.channel_videos_current(&slug).await, |v| {
        let first = v.iter().find(|v| v.is_live != Some(true));
        format!("{} videos, first done: {:?} {}", v.len(), first.and_then(|v| v.uuid()), first.and_then(|v| v.duration).map(format_duration_ms).unwrap_or_default())
    });
    if let Some(id) = videos.as_ref().and_then(|v| v.iter().find(|v| v.is_live != Some(true))).and_then(|v| v.uuid()) {
        report("video_playback_url", api.video_playback_url(id, false).await, |u| u.chars().take(80).collect());
    }
    report("channel_clips", api.channel_clips(&slug, None, clip_sort::VIEWS, clip_sort::TIME_ALL).await, |c| {
        format!("{} clips, next {}", c.clips.len(), c.next_cursor.is_some())
    });
    report("chat_history", api.chat_history(channel.id, None).await, |h| {
        let msgs = h.messages();
        let replies = msgs.iter().filter(|m| m.kind() == MessageKind::Reply).count();
        format!("{} messages ({replies} replies), pinned {}, cursor {:?}", msgs.len(), h.pinned_message().is_some(), h.cursor())
    });
    report("emotes", api.emotes(&slug).await, |c| format!("{:?}", c.iter().map(|c| (c.display_name().to_string(), c.emotes.len())).collect::<Vec<_>>()));
    report("search", api.search(&slug).await, |r| format!("{} items", r.items().len()));
    if let Some(home) = &home {
        println!("first card: {:?}", home.channels.first().map(|c| (&c.username, &c.title, &c.category_name)));
    }
}

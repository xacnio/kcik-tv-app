//! cargo run -p kciktv-core --example probe -- <slug>
//! Hits the unauthenticated GET endpoints and prints each status and the start of the body.
use kciktv_core::{Endpoint, HttpClient};

fn snippet(body: &str) -> String {
    body.chars().take(120).collect::<String>().replace('\n', " ")
}

#[tokio::main]
async fn main() {
    let slug = std::env::args().nth(1).unwrap_or_else(|| "eddie".into());
    let client = HttpClient::new();

    // The channel answers with the ids the other calls need.
    let channel = client.send(Endpoint::GetChannel { slug: slug.clone(), token: None }.request()).await;
    let (channel_id, chatroom_id) = match &channel {
        Ok(r) => {
            println!("GetChannel -> {} {}", r.status, snippet(&r.body));
            let v: serde_json::Value = serde_json::from_str(&r.body).unwrap_or_default();
            (v["id"].as_i64().unwrap_or(0), v["chatroom"]["id"].as_i64().unwrap_or(0))
        }
        Err(e) => {
            println!("GetChannel -> ERR {e}");
            (0, 0)
        }
    };

    let s = || slug.clone();
    let endpoints = [
        Endpoint::GetChannelLivestream { slug: s() },
        Endpoint::GetLivestreams { languages: Some(vec!["en".into()]), sort: "viewer_count_desc".into(), after: None, limit: 2, category_id: None },
        Endpoint::GetChatHistory { chatroom_id: channel_id, cursor: None, start_time: None },
        Endpoint::GetChatMessages { chatroom_id, cursor: None },
        Endpoint::GetChannelClips { slug: s(), cursor: None, sort: "date".into(), time: "all".into() },
        Endpoint::GetChannelVideos { slug: s() },
        Endpoint::GetChannelVideoIds { channel_id },
        Endpoint::GetTopCategories,
        Endpoint::GetSubcategories { limit: 2, page: 1 },
        Endpoint::GetBrowseClips { sort: "view".into(), time: "day".into(), cursor: None },
        Endpoint::GetChatRules { slug: s() },
        Endpoint::GetChannelLinks { slug: s() },
        Endpoint::GetEmotes { slug: s(), token: None },
        Endpoint::GetChatSettings { channel_id },
        Endpoint::GetGifts,
        Endpoint::GetDropCampaigns { token: None },
        Endpoint::GetChatHistoryFromTime { channel_id, start_time: "2026-12-01T00:00:00.000Z".into(), cursor: None },
        Endpoint::SearchCategories { query: "just chatting".into(), query_by: "name".into() },
        Endpoint::GetLatestRelease { owner: "Xacnio".into(), repo: "kcik-tv-app".into() },
    ];
    for ep in endpoints {
        let name = format!("{ep:?}");
        let name = name.split([' ', '{']).next().unwrap_or("").to_string();
        match client.send(ep.request()).await {
            Ok(r) => println!("{name} -> {} {}", r.status, snippet(&r.body)),
            Err(e) => println!("{name} -> ERR {e}"),
        }
    }
}

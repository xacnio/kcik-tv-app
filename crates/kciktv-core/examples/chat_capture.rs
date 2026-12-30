//! Records raw realtime pushes for test fixtures: joins the top live chatrooms as a guest and keeps a few
//! samples of every event name and chat message `type`.
//! cargo run -p kciktv-core --example chat_capture -- <out.json> [seconds] [channels]

use kciktv_core::chat::{ChatClient, ChatListener, Publication};
use kciktv_core::{Endpoint, HttpClient};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

static HTTP: LazyLock<HttpClient> = LazyLock::new(HttpClient::new);

/// Samples kept per key.
const PER_KEY: usize = 4;

#[derive(Default)]
struct Capture {
    samples: Mutex<(HashMap<String, usize>, Vec<Value>)>,
}

impl ChatListener for Capture {
    fn auth_token(&self) -> Option<String> {
        None
    }
    fn user_id(&self) -> i64 {
        0
    }
    fn on_connected(&self) {
        eprintln!("connected");
    }
    fn on_disconnected(&self, reason: String) {
        eprintln!("disconnected: {reason}");
    }
    fn on_reconnecting(&self, attempt: u32, max: u32) {
        eprintln!("reconnecting {attempt}/{max}");
    }
    fn on_max_retries_reached(&self) {
        eprintln!("gave up");
    }
    fn on_subscribed(&self, _channel: String) {}
    fn on_event(&self, e: Publication) {
        let event = e.event.clone().unwrap_or_default();
        let data = e.data.clone().unwrap_or_default();
        let mut key = event.clone();
        if event.contains("ChatMessageEvent") {
            let v: Value = serde_json::from_str(&data).unwrap_or_default();
            key = format!("{event}/{}", v["type"].as_str().unwrap_or(""));
            // Emote-bearing messages are worth a separate sample.
            if v["content"].as_str().is_some_and(|c| c.contains("[emote:")) {
                key.push_str("/emote");
            }
        }
        let mut s = self.samples.lock().unwrap();
        let n = s.0.entry(key.clone()).or_insert(0);
        if *n >= PER_KEY {
            return;
        }
        *n += 1;
        eprintln!("+ {key}");
        s.1.push(json!({ "event": event, "channel": e.channel, "data": data }));
    }
}

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    let out = args.next().expect("output path");
    let seconds: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(120);
    let count: i32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(12);

    let top = HTTP
        .send(
            Endpoint::GetLivestreams {
                languages: None,
                sort: "viewer_count_desc".into(),
                after: None,
                limit: count,
                category_id: None,
            }
            .request(),
        )
        .await
        .expect("livestreams");
    let top: Value = serde_json::from_str(&top.body).expect("livestreams json");
    let slugs: Vec<String> = top["data"]["livestreams"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|l| l["channel"]["slug"].as_str().map(str::to_string))
        .collect();

    let capture = Arc::new(Capture::default());
    let client = ChatClient::new(tokio::runtime::Handle::current(), &HTTP, capture.clone());
    client.connect();
    for slug in &slugs {
        let Ok(reply) = HTTP.send(Endpoint::GetChannel { slug: slug.clone(), token: None }.request()).await else {
            continue;
        };
        let v: Value = serde_json::from_str(&reply.body).unwrap_or_default();
        if let (Some(chatroom), Some(channel)) = (v["chatroom"]["id"].as_i64(), v["id"].as_i64()) {
            eprintln!("join {slug} chatroom {chatroom} channel {channel}");
            client.subscribe_to_chat(chatroom);
            client.subscribe_to_channel_events(channel);
        }
    }

    tokio::time::sleep(Duration::from_secs(seconds)).await;
    client.disconnect();
    let samples = std::mem::take(&mut capture.samples.lock().unwrap().1);
    eprintln!("{} samples", samples.len());
    std::fs::write(&out, serde_json::to_string_pretty(&samples).unwrap()).expect("write");
}

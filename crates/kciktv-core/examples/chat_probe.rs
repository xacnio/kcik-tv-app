//! Live check of the chat connection: connects as a guest, subscribes to the chatroom of the
//! most watched live stream (or `cargo run --example chat_probe -- <channel slug>`), prints the
//! first five chat events and exits.

use kciktv_core::HttpClient;
use kciktv_core::chat::{ChatClient, ChatListener, Publication};
use kciktv_core::http::Request;
use std::sync::{Arc, LazyLock};
use std::time::Duration;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

static HTTP: LazyLock<HttpClient> = LazyLock::new(HttpClient::new);

struct Probe(UnboundedSender<String>);

impl ChatListener for Probe {
    fn auth_token(&self) -> Option<String> {
        None
    }
    fn user_id(&self) -> i64 {
        0
    }
    fn on_connected(&self) {
        println!("connected");
    }
    fn on_disconnected(&self, reason: String) {
        println!("disconnected: {reason}");
    }
    fn on_reconnecting(&self, attempt: u32, max: u32) {
        println!("reconnecting {attempt}/{max}");
    }
    fn on_max_retries_reached(&self) {
        println!("gave up");
    }
    fn on_subscribed(&self, channel: String) {
        println!("subscribed {channel}");
    }
    fn on_event(&self, e: Publication) {
        if e.event.as_deref().is_some_and(|n| n.contains("ChatMessageEvent")) {
            let data = e.data.unwrap_or_default();
            let short: String = data.chars().take(160).collect();
            let _ = self.0.send(format!("[{}] {:?}: {short}", e.channel.unwrap_or_default(), e.event));
        }
    }
}

async fn json(url: &str) -> serde_json::Value {
    let reply = HTTP.send(Request::get(url)).await.expect("request");
    serde_json::from_str(&reply.body).unwrap_or_else(|_| panic!("HTTP {} from {url}", reply.status))
}

#[tokio::main]
async fn main() {
    let slug = match std::env::args().nth(1) {
        Some(s) => s,
        None => {
            let top = json("https://web.kick.com/api/v1/livestreams?limit=1&sort=viewer_count_desc").await;
            top["data"]["livestreams"][0]["channel"]["slug"].as_str().unwrap_or("eddie").to_string()
        }
    };
    let channel = json(&format!("https://kick.com/api/v2/channels/{slug}")).await;
    let chatroom_id = channel["chatroom"]["id"].as_i64().expect("chatroom.id");
    println!("channel {slug}, chatroom {chatroom_id}");

    let (tx, mut rx) = unbounded_channel();
    let client = ChatClient::new(tokio::runtime::Handle::current(), &HTTP, Arc::new(Probe(tx)));
    client.connect();
    client.subscribe_to_chat(chatroom_id);

    let got = tokio::time::timeout(Duration::from_secs(60), async {
        for i in 1..=5 {
            match rx.recv().await {
                Some(line) => println!("{i}. {line}"),
                None => break,
            }
        }
    })
    .await;
    if got.is_err() {
        println!("timed out waiting for chat events");
    }
    println!("connected: {}", client.is_connected());
    client.disconnect();
}

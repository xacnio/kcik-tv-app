//! Anonymous usage counts to Google Analytics 4 (Measurement Protocol), like the Android app's Firebase events:
//! which pages open and which player features get used. Never the account, a channel, a search or a message.
//! Off in Settings › App. Builds made without `KCIKTV_GA_ID` and `KCIKTV_GA_SECRET` at compile time send nothing.

use crate::root::Route;
use crate::system::{prefs, rt};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MEASUREMENT_ID: Option<&str> = option_env!("KCIKTV_GA_ID");
const API_SECRET: Option<&str> = option_env!("KCIKTV_GA_SECRET");
const ENDPOINT: &str = "https://www.google-analytics.com/mp/collect";
/// GA4 takes at most 25 events per request.
const BATCH: usize = 25;
/// Beyond this the oldest go (offline for long).
const MAX_QUEUE: usize = 200;
const FIRST_FLUSH: Duration = Duration::from_secs(15);
const FLUSH_EVERY: Duration = Duration::from_secs(60);
const NOTICE_DELAY: Duration = Duration::from_secs(20);

static QUEUE: Mutex<Vec<serde_json::Value>> = Mutex::new(Vec::new());
/// One session per run, as GA4 counts them.
static SESSION: LazyLock<u64> = LazyLock::new(now_secs);
static CLIENT: LazyLock<Option<reqwest::Client>> = LazyLock::new(|| {
    reqwest::Client::builder()
        .user_agent("KCIKTV")
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(20))
        .build()
        .ok()
});

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn configured() -> bool {
    MEASUREMENT_ID.is_some_and(|s| !s.is_empty()) && API_SECRET.is_some_and(|s| !s.is_empty())
}

/// This build can send and the user hasn't turned it off.
pub fn enabled() -> bool {
    configured() && !prefs::get().analytics_off
}

pub fn set_enabled(on: bool) {
    prefs::update(|p| p.analytics_off = !on);
    if !on {
        QUEUE.lock().unwrap().clear();
    }
}

/// A random install id in GA's `<random>.<seconds>` form; tells installs apart, not people.
fn client_id() -> String {
    let id = prefs::get().analytics_id;
    if !id.is_empty() {
        return id;
    }
    let mut bytes = [0u8; 4];
    let _ = getrandom::fill(&mut bytes);
    let id = format!("{}.{}", u32::from_le_bytes(bytes), now_secs());
    let stored = id.clone();
    prefs::update(move |p| p.analytics_id = stored);
    id
}

/// An event with string params; dropped when analytics is off.
pub fn event_with(name: &'static str, params: &[(&'static str, String)]) {
    if !enabled() {
        return;
    }
    let mut map = serde_json::Map::new();
    for (k, v) in params {
        map.insert((*k).into(), serde_json::Value::String(v.clone()));
    }
    // Without these GA4 counts no sessions or active users.
    map.insert("session_id".into(), (*SESSION).into());
    map.insert("engagement_time_msec".into(), 100.into());
    let mut queue = QUEUE.lock().unwrap();
    queue.push(serde_json::json!({ "name": name, "params": map }));
    if queue.len() > MAX_QUEUE {
        let extra = queue.len() - MAX_QUEUE;
        queue.drain(..extra);
    }
}

pub fn event(name: &'static str) {
    event_with(name, &[]);
}

/// `feature_used`, as Android names it (`quality_1080p`, `playback_speed_1.5x`, …).
pub fn feature(name: impl Into<String>) {
    event_with("feature_used", &[("feature_name", name.into())]);
}

/// The page shown, and for a stream or a video what kind it is (never which).
pub fn route(route: &Route) {
    use crate::player::vod::VodTarget;
    let screen = match route {
        Route::Home => "HOME",
        Route::Browse => "BROWSE",
        Route::Category { .. } => "CATEGORY_DETAILS",
        Route::Search { .. } => "SEARCH",
        Route::Channel { .. } => "CHANNEL_PROFILE",
        Route::Watch { .. } => "WATCH",
        Route::Vod(VodTarget::Video { .. }) => "VOD",
        Route::Vod(VodTarget::Clip { .. }) => "CLIP",
        Route::Following => "FOLLOWING",
        Route::Settings => "SETTINGS",
        Route::Login => "LOGIN",
        Route::Rewards => "REWARDS_HUB",
        Route::Inventory => "INVENTORY",
        Route::Drops => "DROPS",
        Route::Collectibles => "COLLECTIBLES",
        Route::Events => "EVENTS",
        Route::Chats => "CHATS",
        Route::About => "ABOUT",
    };
    event_with("screen_view", &[("screen_name", screen.into())]);
    match route {
        Route::Watch { .. } => event("channel_view"),
        Route::Vod(VodTarget::Video { .. }) => event("vod_view"),
        Route::Vod(VodTarget::Clip { .. }) => event("clip_view"),
        Route::Search { .. } => event("search"),
        _ => {}
    }
}

/// Sends what's queued now and then, and tells once that it's on.
pub fn start(cx: &mut gpui::App) {
    if !configured() {
        return;
    }
    event("app_open");
    if !prefs::get().analytics_notice_seen {
        prefs::update(|p| p.analytics_notice_seen = true);
        if enabled() {
            cx.spawn(async move |cx| {
                cx.background_executor().timer(NOTICE_DELAY).await;
                crate::chat::chat_view::notify::toast(
                    &crate::system::i18n::t("analytics_notice_title"),
                    &crate::system::i18n::t("analytics_notice_body"),
                );
            })
            .detach();
        }
    }
    rt::handle().spawn(async {
        tokio::time::sleep(FIRST_FLUSH).await;
        loop {
            flush().await;
            tokio::time::sleep(FLUSH_EVERY).await;
        }
    });
}

async fn flush() {
    let (Some(id), Some(secret), Some(client)) = (MEASUREMENT_ID, API_SECRET, CLIENT.clone()) else {
        return;
    };
    loop {
        let events: Vec<serde_json::Value> = {
            let mut queue = QUEUE.lock().unwrap();
            if queue.is_empty() || !enabled() {
                queue.clear();
                return;
            }
            let n = queue.len().min(BATCH);
            queue.drain(..n).collect()
        };
        let body = serde_json::json!({
            "client_id": client_id(),
            "non_personalized_ads": true,
            "user_properties": {
                "app_version": { "value": env!("CARGO_PKG_VERSION") },
                "os": { "value": std::env::consts::OS },
            },
            "events": events,
        });
        // The URL carries the API secret: never logged.
        let sent = client
            .post(ENDPOINT)
            .query(&[("measurement_id", id), ("api_secret", secret)])
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body.to_string())
            .send()
            .await;
        match sent {
            Ok(r) if r.status().is_success() => {}
            Ok(r) => {
                log::debug!("analytics: answered {}", r.status().as_u16());
                return;
            }
            Err(_) => {
                log::debug!("analytics: not sent");
                return;
            }
        }
    }
}

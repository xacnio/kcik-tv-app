//! Discord Rich Presence (opt-in) over the local IPC pipe (`\\.\pipe\discord-ipc-N`), as "KCIKTV" or "Kick".
//! The UI polls every few seconds ([`start`]) and hands the activity to a thread owning the pipe, so a missing
//! or slow Discord never stalls the window. Closing the pipe clears the presence.

use crate::system::i18n::{t, tf};
use crate::root::{Root, Route};
use gpui::{App, WeakEntity};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// The Discord application ids; an empty id leaves that identity unusable.
const KCIKTV_APP_ID: &str = "1586805039517933725";
const KICK_APP_ID: &str = "1586805712627961918";

/// The project, on every presence's button.
const PROJECT_URL: &str = "https://github.com/xacnio/kcik-tv-app";
/// Art asset key uploaded to both Discord applications.
const LOGO_ASSET: &str = "logo";

/// Poll interval. Discord takes at most 5 activity updates per 20 seconds.
const POLL: Duration = Duration::from_secs(5);
/// Retry delay after a failed connection (Discord closed or not installed).
const RETRY: Duration = Duration::from_secs(20);
/// A video position jump beyond this (a seek) resends its times.
const DRIFT_MS: i64 = 4_000;

/// Which Discord application the presence appears as.
pub fn app_id(kick: bool) -> &'static str {
    if kick { KICK_APP_ID } else { KCIKTV_APP_ID }
}

/// The chosen identity, else the one that has an id.
fn chosen_app(kick: bool) -> Option<(&'static str, bool)> {
    [kick, !kick]
        .into_iter()
        .map(|k| (app_id(k), k))
        .find(|(id, _)| !id.is_empty())
}

/// The live stream playing.
#[derive(Clone, Debug, Default)]
pub struct Live {
    pub slug: String,
    pub name: String,
    pub avatar: String,
    pub title: String,
    pub category: String,
    pub viewers: i64,
    /// On air (not offline, not still opening).
    pub on_air: bool,
    pub paused: bool,
}

/// The VOD or clip playing.
#[derive(Clone, Debug, Default)]
pub struct Video {
    pub clip: bool,
    /// kick.com's URL for it.
    pub url: String,
    pub title: String,
    pub channel_name: String,
    pub avatar: String,
    pub category: String,
    pub thumbnail: String,
    /// Seconds.
    pub position: f64,
    pub duration: Option<f64>,
    pub paused: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Activity {
    /// Discord's "Watching" (a stream or video) rather than "Playing" (browsing the app).
    watching: bool,
    /// The member list shows `details` instead of the application's name.
    show_details: bool,
    details: String,
    state: String,
    large_image: String,
    large_text: String,
    small_image: String,
    small_text: String,
    start_ms: Option<i64>,
    end_ms: Option<i64>,
    /// "Watch on Kick": (label, URL).
    open: Option<(String, String)>,
}

impl Activity {
    /// Equality ignoring time shifts under [`DRIFT_MS`] (a playing video's start moves a little each poll).
    fn same_as(&self, other: &Activity) -> bool {
        let near = |a: Option<i64>, b: Option<i64>| match (a, b) {
            (Some(a), Some(b)) => (a - b).abs() <= DRIFT_MS,
            (a, b) => a == b,
        };
        let strip = |a: &Activity| Activity {
            start_ms: None,
            end_ms: None,
            ..a.clone()
        };
        strip(self) == strip(other)
            && near(self.start_ms, other.start_ms)
            && near(self.end_ms, other.end_ms)
    }

    fn to_json(&self, as_kick: bool) -> Value {
        let mut a = serde_json::Map::new();
        a.insert("type".into(), json!(if self.watching { 3 } else { 0 }));
        if self.show_details && !as_kick {
            // 2: the member list reads "Watching <details>" (the streamer) instead of the application's name.
            a.insert("status_display_type".into(), json!(2));
        }
        if let Some(text) = field(&self.details) {
            a.insert("details".into(), json!(text));
        }
        if let Some(text) = field(&self.state) {
            a.insert("state".into(), json!(text));
        }
        let mut assets = serde_json::Map::new();
        if let Some(image) = image(&self.large_image) {
            assets.insert("large_image".into(), json!(image));
            if let Some(text) = field(&self.large_text) {
                assets.insert("large_text".into(), json!(text));
            }
        }
        if let Some(image) = image(&self.small_image) {
            assets.insert("small_image".into(), json!(image));
            if let Some(text) = field(&self.small_text) {
                assets.insert("small_text".into(), json!(text));
            }
        }
        if !assets.is_empty() {
            a.insert("assets".into(), Value::Object(assets));
        }
        let mut times = serde_json::Map::new();
        if let Some(start) = self.start_ms {
            times.insert("start".into(), json!(start));
        }
        if let Some(end) = self.end_ms {
            times.insert("end".into(), json!(end));
        }
        if !times.is_empty() {
            a.insert("timestamps".into(), Value::Object(times));
        }
        let mut buttons = Vec::new();
        if let Some((label, url)) = &self.open {
            buttons.push(json!({ "label": button_label(label), "url": url }));
        }
        buttons.push(
            json!({ "label": button_label(&t("discord_button_project")), "url": PROJECT_URL }),
        );
        a.insert("buttons".into(), Value::Array(buttons));
        Value::Object(a)
    }
}

/// A text field as Discord takes it: 2–128 characters (one character is padded), `None` when empty.
fn field(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let mut out: String = text.chars().take(127).collect();
    if out.chars().count() < text.chars().count() {
        out.pop();
        out.push('…');
    }
    if out.chars().count() < 2 {
        out.push(' ');
        out.push('\u{200b}');
    }
    Some(out)
}

fn button_label(text: &str) -> String {
    text.chars().take(31).collect()
}

/// An image Discord can show: an asset key or an https URL it can fetch (`None` when too long).
fn image(source: &str) -> Option<String> {
    let source = source.trim();
    if source.is_empty() || source.len() > 300 {
        return None;
    }
    if source.starts_with("http://") {
        return None;
    }
    Some(source.to_string())
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn live_activity(live: &Live, thumbnail: Option<&str>) -> Activity {
    let name = if live.name.is_empty() {
        live.slug.clone()
    } else {
        live.name.clone()
    };
    let state = if !live.on_air {
        t("discord_offline").to_string()
    } else if live.paused {
        t("discord_paused").to_string()
    } else if !live.title.is_empty() {
        live.title.clone()
    } else {
        live.category.clone()
    };
    // The stream's picture big with the avatar in its corner; the avatar big when there's no picture.
    let (large_image, small_image) = match thumbnail.filter(|_| live.on_air) {
        Some(thumb) => (thumb.to_string(), live.avatar.clone()),
        None => (live.avatar.clone(), LOGO_ASSET.to_string()),
    };
    let large_text = if !live.category.is_empty() {
        live.category.clone()
    } else {
        name.clone()
    };
    let small_text = if live.on_air && live.viewers > 0 {
        tf("discord_viewers", &[&live.viewers]).to_string()
    } else {
        name.clone()
    };
    Activity {
        watching: true,
        show_details: true,
        details: name,
        state,
        large_image,
        large_text,
        small_image,
        small_text,
        // Time counts from when the stream was opened here (set by [`start`]'s loop), not the broadcast start.
        start_ms: None,
        end_ms: None,
        open: Some((
            t("discord_button_watch").to_string(),
            format!("https://kick.com/{}", live.slug),
        )),
    }
}

fn video_activity(video: &Video) -> Activity {
    let kind = if video.clip {
        t("discord_clip")
    } else {
        t("discord_past_broadcast")
    };
    let state = if video.paused {
        format!("{} · {}", t("discord_paused"), video.title)
    } else if video.title.is_empty() {
        kind.to_string()
    } else {
        video.title.clone()
    };
    let large_text = if video.category.is_empty() {
        kind.to_string()
    } else {
        format!("{kind} · {}", video.category)
    };
    let (start_ms, end_ms) = if video.paused {
        (None, None)
    } else {
        let start = now_ms() - (video.position * 1000.) as i64;
        let end = video
            .duration
            .filter(|d| *d > 0.)
            .map(|d| start + (d * 1000.) as i64);
        (Some(start), end)
    };
    let (large_image, small_image) = if video.thumbnail.is_empty() {
        (video.avatar.clone(), LOGO_ASSET.to_string())
    } else {
        (video.thumbnail.clone(), video.avatar.clone())
    };
    Activity {
        watching: true,
        show_details: true,
        details: video.channel_name.clone(),
        state,
        large_image,
        large_text,
        small_image,
        small_text: video.channel_name.clone(),
        start_ms,
        end_ms,
        open: (!video.url.is_empty())
            .then(|| (t("discord_button_watch").to_string(), video.url.clone())),
    }
}

/// Browsing the app: the page, and the channel or category it's about.
fn page_activity(route: &Route, about: Option<(String, String)>, since: i64) -> Activity {
    let key = match route {
        Route::Home => "discord_page_home",
        Route::Browse => "discord_page_browse",
        Route::Category { .. } => "discord_page_category",
        Route::Search { .. } => "discord_page_search",
        Route::Channel { .. } => "discord_page_channel",
        Route::Following => "discord_page_following",
        Route::Settings | Route::About => "discord_page_settings",
        Route::Login => "discord_page_login",
        Route::Rewards | Route::Inventory | Route::Drops | Route::Collectibles => {
            "discord_page_rewards"
        }
        Route::Events => "discord_page_events",
        Route::Chats => "discord_page_chats",
        Route::Watch { .. } | Route::Vod(_) => "discord_page_home",
    };
    let mut activity = Activity {
        details: t(key).to_string(),
        large_image: LOGO_ASSET.to_string(),
        large_text: "KCIKTV".to_string(),
        start_ms: Some(since),
        ..Activity::default()
    };
    if let Some((name, picture)) = about {
        activity.state = name.clone();
        if !picture.is_empty() {
            activity.large_image = picture;
            activity.large_text = name;
            activity.small_image = LOGO_ASSET.to_string();
            activity.small_text = "KCIKTV".to_string();
        }
        if let Route::Channel { slug } = route {
            activity.open = Some((
                t("discord_button_channel").to_string(),
                format!("https://kick.com/{slug}"),
            ));
        }
    }
    activity
}

pub fn enabled() -> bool {
    crate::system::prefs::get().discord_presence
}

pub fn set_enabled(on: bool) {
    crate::system::prefs::update(|p| p.discord_presence = on);
}

/// The presence appears as the "Kick" application (else "KCIKTV").
pub fn as_kick() -> bool {
    crate::system::prefs::get().discord_as_kick
}

pub fn set_as_kick(kick: bool) {
    crate::system::prefs::update(|p| p.discord_as_kick = kick);
}

/// What the pipe thread should show; `None` clears it (the pipe closes).
struct Wanted {
    app_id: &'static str,
    as_kick: bool,
    activity: Option<Activity>,
}

#[cfg(windows)]
mod pipe {
    use serde_json::{Value, json};
    use std::fs::File;
    use std::io::{Read, Write};

    pub struct Pipe {
        file: File,
        nonce: u64,
    }

    const HANDSHAKE: u32 = 0;
    const FRAME: u32 = 1;
    const CLOSE: u32 = 2;
    const PING: u32 = 3;
    const PONG: u32 = 4;

    impl Pipe {
        /// The first Discord pipe that answers, handshaking as `app_id`.
        pub fn open(app_id: &str) -> Result<Pipe, String> {
            let mut last = String::from("Discord is not running");
            for n in 0..10 {
                let path = format!(r"\\.\pipe\discord-ipc-{n}");
                let file = match std::fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(&path)
                {
                    Ok(f) => f,
                    Err(_) => continue,
                };
                let mut pipe = Pipe { file, nonce: 0 };
                match pipe.handshake(app_id) {
                    Ok(()) => return Ok(pipe),
                    Err(e) => last = e,
                }
            }
            Err(last)
        }

        fn handshake(&mut self, app_id: &str) -> Result<(), String> {
            self.write(HANDSHAKE, &json!({ "v": 1, "client_id": app_id }))?;
            let (op, body) = self.read()?;
            match op {
                FRAME if body.get("evt").and_then(Value::as_str) == Some("READY") => Ok(()),
                _ => Err(describe(&body)),
            }
        }

        /// Sets (or with `None` clears) the activity and waits for Discord's answer.
        pub fn set_activity(&mut self, activity: Option<Value>) -> Result<(), String> {
            self.nonce += 1;
            let nonce = format!("kciktv-{}", self.nonce);
            self.write(
                FRAME,
                &json!({
                    "cmd": "SET_ACTIVITY",
                    "args": { "pid": std::process::id(), "activity": activity },
                    "nonce": nonce,
                }),
            )?;
            loop {
                let (op, body) = self.read()?;
                match op {
                    PING => self.write(PONG, &body)?,
                    CLOSE => return Err(describe(&body)),
                    FRAME if body.get("nonce").and_then(Value::as_str) == Some(nonce.as_str()) => {
                        return if body.get("evt").and_then(Value::as_str) == Some("ERROR") {
                            Err(describe(&body))
                        } else {
                            Ok(())
                        };
                    }
                    _ => {}
                }
            }
        }

        fn write(&mut self, op: u32, body: &Value) -> Result<(), String> {
            let data = serde_json::to_vec(body).map_err(|e| e.to_string())?;
            let mut frame = Vec::with_capacity(8 + data.len());
            frame.extend_from_slice(&op.to_le_bytes());
            frame.extend_from_slice(&(data.len() as u32).to_le_bytes());
            frame.extend_from_slice(&data);
            self.file.write_all(&frame).map_err(|e| e.to_string())?;
            self.file.flush().map_err(|e| e.to_string())
        }

        fn read(&mut self) -> Result<(u32, Value), String> {
            let mut head = [0u8; 8];
            self.file.read_exact(&mut head).map_err(|e| e.to_string())?;
            let op = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
            let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
            if len > 1 << 20 {
                return Err(format!("frame too big ({len} bytes)"));
            }
            let mut data = vec![0u8; len];
            self.file.read_exact(&mut data).map_err(|e| e.to_string())?;
            let body = serde_json::from_slice(&data).unwrap_or(Value::Null);
            Ok((op, body))
        }
    }

    /// Discord's refusal reason (`{"code":4000,"message":"Invalid Client ID"}`, or under `data`).
    fn describe(body: &Value) -> String {
        let at = body.get("data").unwrap_or(body);
        match (at.get("code"), at.get("message").and_then(Value::as_str)) {
            (Some(code), Some(message)) => format!("{message} ({code})"),
            (_, Some(message)) => message.to_string(),
            _ => "unexpected answer".to_string(),
        }
    }
}

#[cfg(not(windows))]
mod pipe {
    use serde_json::Value;
    pub struct Pipe;
    impl Pipe {
        pub fn open(_: &str) -> Result<Pipe, String> {
            Err("not supported on this system".into())
        }
        pub fn set_activity(&mut self, _: Option<Value>) -> Result<(), String> {
            Ok(())
        }
    }
}

/// The pipe thread: shows the latest wanted activity, reconnecting when Discord comes back.
fn run(rx: mpsc::Receiver<Wanted>) {
    let mut wanted: Option<Wanted> = None;
    let mut pipe: Option<(pipe::Pipe, &'static str)> = None;
    let mut shown: Option<Activity> = None;
    let mut failed_at: Option<Instant> = None;
    loop {
        let first = match rx.recv_timeout(RETRY) {
            Ok(w) => Some(w),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        };
        // Only the latest matters.
        if let Some(w) = rx.try_iter().last().or(first) {
            wanted = Some(w);
        }
        let Some(want) = &wanted else { continue };
        let Some(activity) = &want.activity else {
            if pipe.take().is_some() {
                log::info!("discord presence: cleared");
            }
            shown = None;
            continue;
        };
        // Another identity: reconnect as it.
        if pipe.as_ref().is_some_and(|(_, id)| *id != want.app_id) {
            pipe = None;
            shown = None;
        }
        if pipe.is_none() {
            if failed_at.is_some_and(|at| at.elapsed() < RETRY) {
                continue;
            }
            match pipe::Pipe::open(want.app_id) {
                Ok(p) => {
                    log::info!(
                        "discord presence: connected as {}",
                        if want.as_kick { "Kick" } else { "KCIKTV" }
                    );
                    pipe = Some((p, want.app_id));
                    failed_at = None;
                }
                Err(e) => {
                    log::debug!("discord presence: not connected: {e}");
                    failed_at = Some(Instant::now());
                    continue;
                }
            }
        }
        if shown.as_ref().is_some_and(|s| s.same_as(activity)) {
            continue;
        }
        let Some((p, _)) = pipe.as_mut() else {
            continue;
        };
        match p.set_activity(Some(activity.to_json(want.as_kick))) {
            Ok(()) => {
                log::debug!(
                    "discord presence: {} · {}",
                    activity.details,
                    activity.state
                );
                shown = Some(activity.clone());
            }
            Err(e) => {
                log::info!("discord presence: lost Discord: {e}");
                pipe = None;
                shown = None;
                failed_at = Some(Instant::now());
            }
        }
    }
}

/// The live stream's thumbnail, fetched once per broadcast and every few minutes (Kick renews it).
#[derive(Default)]
struct Thumbs {
    slug: String,
    url: Option<String>,
    asked: Option<Instant>,
    pending: bool,
}

const THUMB_EVERY: Duration = Duration::from_secs(300);

/// What to show now: the playing stream or video first, else the page.
fn current(
    root: &WeakEntity<Root>,
    thumbs: &Thumbs,
    page_since: i64,
    cx: &App,
) -> Option<(Activity, Option<Live>)> {
    let root = root.upgrade()?;
    let root = root.read(cx);
    if let Some(video) = root.playing_video(cx) {
        return Some((video_activity(&video), None));
    }
    if let Some(watch) = root.watching() {
        let live = watch.read(cx).presence();
        let thumb = (thumbs.slug == live.slug)
            .then_some(thumbs.url.as_deref())
            .flatten();
        return Some((live_activity(&live, thumb), Some(live)));
    }
    Some((
        page_activity(root.route(), root.page_presence(cx), page_since),
        None,
    ))
}

/// Starts following the window once; idle while the setting is off.
pub fn start(root: WeakEntity<Root>, cx: &mut App) {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    let (tx, rx) = mpsc::channel::<Wanted>();
    if std::thread::Builder::new()
        .name("discord-presence".into())
        .spawn(move || run(rx))
        .is_err()
    {
        return;
    }
    let thumbs = std::sync::Arc::new(std::sync::Mutex::new(Thumbs::default()));
    cx.spawn(async move |cx| {
        let mut was_on = false;
        let mut page_key = String::new();
        let mut page_since = now_ms();
        let mut watch_slug = String::new();
        let mut watch_since = now_ms();
        loop {
            cx.background_executor().timer(POLL).await;
            let on = enabled();
            let app = chosen_app(as_kick());
            let Some((app_id, kick)) = app.filter(|_| on) else {
                if was_on {
                    was_on = false;
                    let _ = tx.send(Wanted {
                        app_id: "",
                        as_kick: false,
                        activity: None,
                    });
                }
                continue;
            };
            was_on = true;
            let Ok(Some((mut activity, live))) = cx.update(|cx| {
                let guard = thumbs.lock().unwrap_or_else(|e| e.into_inner());
                current(&root, &guard, page_since, cx)
            }) else {
                return;
            };
            // Browsing: the time counts from when this page opened.
            if !activity.watching {
                let key = format!("{}|{}", activity.details, activity.state);
                if key != page_key {
                    page_key = key;
                    page_since = now_ms();
                    activity.start_ms = Some(page_since);
                }
            } else {
                page_key.clear();
            }
            match &live {
                Some(live) => {
                    if live.slug != watch_slug {
                        watch_slug = live.slug.clone();
                        watch_since = now_ms();
                    }
                    if live.on_air && !live.paused {
                        activity.start_ms = Some(watch_since);
                    }
                }
                None => watch_slug.clear(),
            }
            if let Some(live) = live.filter(|l| l.on_air) {
                ask_thumbnail(&thumbs, &live.slug);
            }
            if tx
                .send(Wanted {
                    app_id,
                    as_kick: kick,
                    activity: Some(activity),
                })
                .is_err()
            {
                return;
            }
        }
    })
    .detach();
}

/// Fetches the stream's current thumbnail when unknown or stale.
fn ask_thumbnail(thumbs: &std::sync::Arc<std::sync::Mutex<Thumbs>>, slug: &str) {
    {
        let mut t = thumbs.lock().unwrap_or_else(|e| e.into_inner());
        if t.pending {
            return;
        }
        let fresh = t.slug == slug && t.asked.is_some_and(|at| at.elapsed() < THUMB_EVERY);
        if fresh {
            return;
        }
        if t.slug != slug {
            t.slug = slug.to_string();
            t.url = None;
        }
        t.pending = true;
        t.asked = Some(Instant::now());
    }
    let thumbs = thumbs.clone();
    let slug = slug.to_string();
    crate::system::rt::handle().spawn(async move {
        let found = crate::system::rt::api().channel_livestream(&slug).await;
        let url = match found {
            Ok(live) => live
                .and_then(|l| l.thumbnail)
                .and_then(|t| t.best().or(t.url))
                .filter(|u| u.starts_with("https://")),
            Err(e) => {
                log::debug!("discord presence: no thumbnail for {slug}: {e}");
                None
            }
        };
        let mut t = thumbs.lock().unwrap_or_else(|e| e.into_inner());
        t.pending = false;
        if t.slug == slug {
            t.url = url.map(|u| fresh_thumbnail(&u, now_ms()));
        }
    });
}

/// The `?height=` values Kick's thumbnail URL accepts; any other value or an added parameter is refused.
const THUMB_HEIGHTS: [u32; 4] = [360, 480, 720, 1080];

/// The thumbnail URL with its height rotated over time: Discord caches one image per URL, so this makes it fetch
/// the current frame. URLs without that parameter stay as they are.
fn fresh_thumbnail(url: &str, now_ms: i64) -> String {
    let Some(at) = url.find("height=") else {
        return url.to_string();
    };
    let rest = &url[at + "height=".len()..];
    let end = rest.find('&').unwrap_or(rest.len());
    if rest[..end].parse::<u32>().is_err() {
        return url.to_string();
    }
    let turn =
        (now_ms / 1000 / THUMB_EVERY.as_secs() as i64).rem_euclid(THUMB_HEIGHTS.len() as i64);
    format!(
        "{}height={}{}",
        &url[..at],
        THUMB_HEIGHTS[turn as usize],
        &rest[end..]
    )
}

#[cfg(test)]
mod tests {
    use super::fresh_thumbnail;

    #[test]
    fn the_thumbnail_changes_only_its_height() {
        let url = "https://web.kick.com/api/v1/channels/1/thumbnail.jpeg?height=480";
        let a = fresh_thumbnail(url, 0);
        let b = fresh_thumbnail(url, 300_000);
        assert_ne!(a, b);
        for u in [&a, &b] {
            assert!(u.starts_with("https://web.kick.com/api/v1/channels/1/thumbnail.jpeg?height="));
            let h: u32 = u.rsplit('=').next().unwrap().parse().unwrap();
            assert!(super::THUMB_HEIGHTS.contains(&h));
        }
        assert_eq!(fresh_thumbnail("https://x/a.jpg", 0), "https://x/a.jpg");
    }
}

#[cfg(test)]
mod activity_tests {
    use super::*;

    #[test]
    fn fields_fit_discord_limits() {
        assert_eq!(field(""), None);
        assert_eq!(field("   "), None);
        assert_eq!(field("a").unwrap().chars().count(), 3);
        let long = "x".repeat(400);
        let cut = field(&long).unwrap();
        assert!(cut.chars().count() <= 128);
        assert!(cut.ends_with('…'));
    }

    #[test]
    fn a_small_seek_is_not_sent_again() {
        let a = Activity {
            start_ms: Some(1_000_000),
            end_ms: Some(2_000_000),
            ..Activity::default()
        };
        let near = Activity {
            start_ms: Some(1_001_500),
            end_ms: Some(2_001_500),
            ..a.clone()
        };
        let far = Activity {
            start_ms: Some(1_030_000),
            ..a.clone()
        };
        assert!(a.same_as(&near));
        assert!(!a.same_as(&far));
    }

    #[test]
    fn the_project_button_is_always_there() {
        let json = Activity::default().to_json(false);
        let buttons = json["buttons"].as_array().unwrap();
        assert_eq!(buttons.last().unwrap()["url"], PROJECT_URL);
        assert!(json.get("details").is_none());
    }
}

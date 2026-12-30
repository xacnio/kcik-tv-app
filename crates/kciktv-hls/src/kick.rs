//! Resolves a Kick channel through its public channel endpoint and opens its live stream. The signed
//! HLS address (`playback_url`) expires, so fetch it again whenever the viewer opens the channel.

use std::sync::LazyLock;
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde_json::Value;

use crate::error::HlsError;
use crate::ivs_llhls::{available_heights, IvsLowLatencyHlsStream, IvsOptions, LogFn, QualitiesFn, QualityFn};
use crate::net::{escape_data_string, io_error, parse_date_time, transport_error, unescape_data_string};
use crate::platform::PlatformKind;

/// A public Kick channel and the current address of its live stream, if it is live.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KickChannel {
    pub slug: String,
    pub name: String,
    pub logo_url: String,
    pub playback_url: Option<String>,
    pub category: String,
    pub title: String,
    pub started_utc: Option<DateTime<Utc>>,
}

const RESERVED_PATHS: [&str; 6] = ["categories", "category", "following", "search", "subscriptions", "video"];

pub const BROWSER_USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/143.0.0.0 Safari/537.36";

static HTTP: LazyLock<ureq::Agent> = LazyLock::new(|| {
    ureq::AgentBuilder::new().timeout(Duration::from_secs(15)).redirects(50).user_agent(BROWSER_USER_AGENT).build()
});

pub fn channel_address(slug: &str) -> String {
    format!("https://kick.com/{}", escape_data_string(slug))
}

/// Opens a Kick channel through its low-latency HLS as one MPEG-TS stream from the live edge.
pub fn open_live_stream(
    playback_url: &str,
    log: Option<LogFn>,
    maximum_height: i32,
    quality_changed: Option<QualityFn>,
    qualities_found: Option<QualitiesFn>,
) -> anyhow::Result<IvsLowLatencyHlsStream> {
    open_live_stream_with(playback_url, log, maximum_height, quality_changed, qualities_found, None)
}

/// [`open_live_stream`], with the rendition chosen by `adaptive` (Auto) under `maximum_height`.
pub fn open_live_stream_with(
    playback_url: &str,
    log: Option<LogFn>,
    maximum_height: i32,
    quality_changed: Option<QualityFn>,
    qualities_found: Option<QualitiesFn>,
    adaptive: Option<std::sync::Arc<std::sync::Mutex<crate::Abr>>>,
) -> anyhow::Result<IvsLowLatencyHlsStream> {
    open_live_stream_routed(playback_url, log, maximum_height, quality_changed, qualities_found, adaptive, false)
}

/// [`open_live_stream_with`], read through the proxy ([`crate::set_proxy`]) with `via_proxy`.
pub fn open_live_stream_routed(
    playback_url: &str,
    log: Option<LogFn>,
    maximum_height: i32,
    quality_changed: Option<QualityFn>,
    qualities_found: Option<QualitiesFn>,
    adaptive: Option<std::sync::Arc<std::sync::Mutex<crate::Abr>>>,
    via_proxy: bool,
) -> anyhow::Result<IvsLowLatencyHlsStream> {
    IvsLowLatencyHlsStream::new(
        PlatformKind::Kick,
        playback_url,
        BROWSER_USER_AGENT,
        IvsOptions {
            log,
            quick_start_height: 360,
            maximum_height,
            quality_changed,
            qualities_found,
            adaptive,
            via_proxy,
            ..Default::default()
        },
    )
}

/// The heights (e.g. 1080, 720, 480, 360, 160) the stream's master playlist offers, best first.
pub fn list_qualities(playback_url: &str) -> Result<Vec<i32>, HlsError> {
    let request = HTTP.get(playback_url);
    let response = match request.call() {
        Ok(response) => response,
        Err(ureq::Error::Status(code, _)) => {
            return Err(HlsError::with_detail("Kick refused the stream playlist", format!("HTTP {code}")))
        }
        Err(ureq::Error::Transport(transport)) => return Err(transport_error(transport)),
    };
    let master = response.into_string().map_err(io_error)?;
    Ok(available_heights(&master))
}

/// Accepts a channel name, @name, or a kick.com/name link.
pub fn slug_from_input(input: &str) -> Option<String> {
    let mut text = input.trim().to_owned();
    if let Some(rest) = text.strip_prefix('@') {
        text = rest.to_owned();
    }

    if let Ok(uri) = url::Url::parse(&text) {
        let host = uri.host_str().unwrap_or("");
        if !matches!(uri.scheme(), "http" | "https")
            || !(host.eq_ignore_ascii_case("kick.com") || host.eq_ignore_ascii_case("www.kick.com"))
        {
            return None;
        }
        text = unescape_data_string(uri.path().split('/').find(|part| !part.is_empty()).unwrap_or(""));
        if RESERVED_PATHS.iter().any(|reserved| reserved.eq_ignore_ascii_case(&text)) {
            return None;
        }
    }

    let text = text.trim().trim_matches('/');
    let valid = (1..=80).contains(&text.chars().count())
        && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    valid.then(|| text.to_ascii_lowercase())
}

pub fn get_channel(slug: &str) -> Result<KickChannel, HlsError> {
    let normal = slug_from_input(slug).ok_or_else(|| HlsError::new("The Kick channel address is not valid."))?;

    let url = format!("https://kick.com/api/v2/channels/{}", escape_data_string(&normal));
    // The site's firewall blocks the lowercase accept-encoding header the client adds on its own.
    let request = HTTP.get(&url).set("Accept", "application/json").set("Accept-Encoding", "gzip");
    let response = match request.call() {
        Ok(response) => response,
        Err(ureq::Error::Status(404, _)) => return Err(HlsError::new("The Kick channel was not found.")),
        Err(ureq::Error::Status(code, _)) => {
            return Err(HlsError::with_detail("Kick refused the request", format!("HTTP {code}")))
        }
        Err(ureq::Error::Transport(transport)) => return Err(transport_error(transport)),
    };
    let mut body = Vec::new();
    std::io::Read::read_to_end(&mut response.into_reader(), &mut body).map_err(io_error)?;
    let root: Value = serde_json::from_slice(&body)
        .map_err(|e| HlsError::new("Kick did not return channel information.").caused_by(e))?;
    channel_from_json(&root, &normal)
}

fn channel_from_json(root: &Value, normal: &str) -> Result<KickChannel, HlsError> {
    if !root.is_object() {
        return Err(HlsError::new("Kick did not return channel information."));
    }
    let returned_slug = text(root, "slug");
    let user = root.get("user").unwrap_or(&Value::Null);
    let live = root.get("livestream").unwrap_or(&Value::Null);
    let category = live
        .get("categories")
        .and_then(Value::as_array)
        .and_then(|categories| categories.first())
        .filter(|first| first.is_object())
        .map(|first| text(first, "name"))
        .unwrap_or_default();
    let name = text(user, "username");
    // Kick sends a playback address for an offline channel too; only a livestream says it is on the air.
    let on_air = live.is_object() && live.get("is_live") != Some(&Value::Bool(false));
    let playback = text(root, "playback_url");
    let fallback = if returned_slug.is_empty() { normal.to_owned() } else { returned_slug.clone() };
    Ok(KickChannel {
        slug: fallback.clone(),
        name: if name.is_empty() { fallback } else { name },
        logo_url: text(user, "profile_pic"),
        playback_url: (on_air && !playback.is_empty()).then_some(playback),
        category,
        title: text(live, "session_title"),
        started_utc: parse_date_time(&text(live, "created_at"), false),
    })
}

fn text(item: &Value, name: &str) -> String {
    item.get(name).and_then(Value::as_str).unwrap_or("").to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert_eq!(slug_from_input("@Streamer").as_deref(), Some("streamer"));
        assert_eq!(slug_from_input("https://www.kick.com/Streamer?x=1").as_deref(), Some("streamer"));
        assert_eq!(slug_from_input("https://kick.com/categories/just-chatting"), None);
        assert_eq!(slug_from_input("https://example.com/streamer"), None);
        assert_eq!(slug_from_input("bad name"), None);
        assert_eq!(channel_address("streamer"), "https://kick.com/streamer");
    }

    #[test]
    fn channel_json() {
        let json: Value = serde_json::from_str(
            r#"{"slug":"streamer","playback_url":"https://x/master.m3u8","user":{"username":"Streamer","profile_pic":"p.png"},
            "livestream":{"is_live":true,"session_title":"Hello","created_at":"2026-01-01T10:00:00Z",
            "categories":[{"name":"Just Chatting"}]}}"#,
        )
        .unwrap();
        let channel = channel_from_json(&json, "streamer").unwrap();
        assert_eq!(channel.name, "Streamer");
        assert_eq!(channel.playback_url.as_deref(), Some("https://x/master.m3u8"));
        assert_eq!(channel.category, "Just Chatting");
        assert_eq!(channel.started_utc.map(|d| d.timestamp()), Some(1_767_261_600));

        let offline: Value = serde_json::from_str(r#"{"playback_url":"https://x","livestream":null}"#).unwrap();
        let channel = channel_from_json(&offline, "streamer").unwrap();
        assert_eq!(
            (channel.slug.as_str(), channel.name.as_str(), channel.playback_url),
            ("streamer", "streamer", None)
        );
    }
}

//! The signed-in user's feed (`private-userfeed.{user_id}`): what kick.com's own go-live notice is built from.

use serde::Deserialize;

/// The event a followed channel's going live arrives as.
pub const STREAM_STARTED: &str = "NotifyFollowersStreamHasStarted";

/// A followed channel went live.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamStarted {
    pub slug: String,
    /// The channel's display name (from the notice's `<strong>`), else the slug.
    pub username: String,
    pub title: String,
    /// Often empty.
    pub profile_picture: Option<String>,
}

#[derive(Deserialize)]
struct Raw {
    #[serde(default)]
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    path: String,
    #[serde(default)]
    profile_picture: Option<String>,
}

/// Reads the event's data (a JSON string): `{"title":"<strong>Name</strong> just went live!","description":…,"path":"/slug",…}`.
pub fn parse_stream_started(data: &str) -> Option<StreamStarted> {
    let raw: Raw = serde_json::from_str(data).ok()?;
    let slug = raw.path.trim().trim_start_matches('/').split(['/', '?', '#']).next().unwrap_or("").to_string();
    if slug.is_empty() {
        return None;
    }
    let username = raw
        .title
        .split_once("<strong>")
        .and_then(|(_, rest)| rest.split_once("</strong>"))
        .map(|(name, _)| name.trim().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| slug.clone());
    Some(StreamStarted {
        slug,
        username,
        title: raw.description.trim().to_string(),
        profile_picture: raw.profile_picture.filter(|p| !p.trim().is_empty()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_kicks_notice() {
        let data = r#"{"user_id":1000004,"title":"\u003cstrong\u003eEddie\u003c/strong\u003e just went live!","description":"Test stream...","path":"/eddie","profile_picture":""}"#;
        let s = parse_stream_started(data).unwrap();
        assert_eq!(s.slug, "eddie");
        assert_eq!(s.username, "Eddie");
        assert_eq!(s.title, "Test stream...");
        assert_eq!(s.profile_picture, None);
        assert_eq!(parse_stream_started(r#"{"title":"x","path":""}"#), None);
        assert_eq!(parse_stream_started(r#"{"title":"no tags","path":"/abc"}"#).unwrap().username, "abc");
    }
}

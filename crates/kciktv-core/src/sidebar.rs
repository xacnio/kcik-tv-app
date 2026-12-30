//! kick.com's sidebar lists (signed in): followed channels (`api/v2/channels/followed`), "Similar channels"
//! (`recommendations/channels/similar`) and "You may also like" (`recommendations/livestreams/sidebar`).

use crate::api::KickApi;
use crate::endpoints::Endpoint;
use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One channel in a sidebar list.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SideChannel {
    pub id: i64,
    pub slug: String,
    /// The name as Kick shows it.
    pub name: String,
    pub avatar: Option<String>,
    pub live: bool,
    pub viewers: Option<i64>,
    pub category: Option<String>,
    pub title: Option<String>,
    pub thumbnail: Option<String>,
}

/// A page of Kick's suggestions and where the next one starts.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SuggestedPage {
    pub channels: Vec<SideChannel>,
    pub next: Option<String>,
}

/// A page of followed channels and where the next one starts.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FollowedPage {
    pub channels: Vec<SideChannel>,
    pub next: Option<i64>,
}

fn s(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string)
}
fn n(v: &Value, k: &str) -> Option<i64> {
    let x = v.get(k)?;
    x.as_i64().or_else(|| x.as_str()?.parse().ok())
}
/// The viewer count, also when the channel asks to hide it (Kick sends it either way).
fn viewers(v: &Value) -> Option<i64> {
    n(v, "viewer_count")
}

/// A list of Kick's sidebar channel rows: `[{channel_id, channel_slug, user_username, is_live, ...}]`.
fn channel_rows(list: Option<&Value>) -> Vec<SideChannel> {
    list.and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|c| {
                    let slug = s(c, "channel_slug")?;
                    let live = c.get("is_live").and_then(Value::as_bool).unwrap_or(false);
                    Some(SideChannel {
                        id: n(c, "channel_id").unwrap_or(0),
                        name: s(c, "user_username").unwrap_or_else(|| slug.clone()),
                        slug,
                        avatar: s(c, "profile_picture"),
                        live,
                        viewers: if live { viewers(c) } else { None },
                        category: if live { s(c, "category_name") } else { None },
                        title: if live { s(c, "session_title") } else { None },
                        thumbnail: None,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// `api/v2/channels/followed`'s answer: `{channels: [...], nextCursor}`.
pub fn followed_page(v: &Value) -> FollowedPage {
    FollowedPage { channels: channel_rows(v.get("channels")), next: n(v, "nextCursor") }
}

/// `api/internal/v1/user/moderators`' answer (`{data: {channels: [...]}}`): live by viewers, then by name.
pub fn moderated(v: &Value) -> Vec<SideChannel> {
    let mut list = channel_rows(v.pointer("/data/channels"));
    let mut seen = std::collections::HashSet::new();
    list.retain(|c| seen.insert(c.slug.to_ascii_lowercase()));
    list.sort_by(|a, b| {
        b.live
            .cmp(&a.live)
            .then_with(|| b.viewers.unwrap_or(0).cmp(&a.viewers.unwrap_or(0)))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    list
}

/// `recommendations/channels/similar`'s answer: `{data: {channels: [{id, slug, username, profile_pic, livestream}]}}`.
pub fn similar(v: &Value) -> Vec<SideChannel> {
    v.pointer("/data/channels")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|c| {
                    let slug = s(c, "slug")?;
                    let ls = c.get("livestream").filter(|l| l.is_object());
                    Some(SideChannel {
                        id: n(c, "id").unwrap_or(0),
                        name: s(c, "username").unwrap_or_else(|| slug.clone()),
                        slug,
                        avatar: s(c, "profile_pic"),
                        live: ls.is_some(),
                        viewers: ls.and_then(viewers),
                        category: ls.and_then(|l| l.get("category")).and_then(|c| s(c, "name")),
                        title: ls.and_then(|l| s(l, "title")),
                        thumbnail: ls.and_then(|l| l.get("thumbnail")).and_then(|t| s(t, "src")),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// `recommendations/livestreams/sidebar`'s answer: `{data: {livestreams: [{channel: {...}, category, title, ...}]}}`.
pub fn suggested(v: &Value) -> Vec<SideChannel> {
    v.pointer("/data/livestreams")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|l| {
                    let c = l.get("channel")?;
                    let slug = s(c, "slug")?;
                    Some(SideChannel {
                        id: n(c, "id").unwrap_or(0),
                        name: s(c, "username").unwrap_or_else(|| slug.clone()),
                        slug,
                        avatar: s(c, "profile_pic"),
                        live: true,
                        viewers: viewers(l),
                        category: l.get("category").and_then(|c| s(c, "name")),
                        title: s(l, "title"),
                        thumbnail: l.get("thumbnail").and_then(|t| s(t, "src")),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// `recommendations/livestreams/list`'s answer: [`suggested`]'s list and `data.pagination.next_cursor`.
pub fn suggested_page(v: &Value) -> SuggestedPage {
    SuggestedPage {
        channels: suggested(v),
        next: v
            .pointer("/data/pagination/next_cursor")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
    }
}

impl KickApi {
    async fn sidebar_json(&self, endpoint: Endpoint) -> Result<Value> {
        let r = self.http().send(endpoint.request()).await?;
        if !r.is_success() {
            return Err(Error::Status { status: r.status, body: r.body });
        }
        r.json()
    }

    /// The followed channels from `cursor` on (live first, then offline), as kick.com's sidebar pages them.
    pub async fn sidebar_followed(&self, cursor: Option<i64>, limit: u32) -> Result<FollowedPage> {
        let token = self.require_bearer()?;
        Ok(followed_page(&self.sidebar_json(Endpoint::SidebarFollowed { cursor, limit, token }).await?))
    }

    /// The channels the user moderates, live first (Kick's `user/moderators`).
    pub async fn sidebar_moderated(&self) -> Result<Vec<SideChannel>> {
        Ok(moderated(&self.user_moderators_raw().await?))
    }

    /// Channels like `channel_id` that are live (`lang`: the user's language, as kick.com sends it).
    pub async fn similar_channels(&self, channel_id: i64, lang: &str, limit: u32) -> Result<Vec<SideChannel>> {
        let token = self.require_bearer()?;
        let v = self
            .sidebar_json(Endpoint::SimilarChannels { channel_id, lang: lang.into(), limit, token })
            .await?;
        Ok(similar(&v))
    }

    /// Kick's suggestions from `cursor` on (none: the first page), `limit` a page.
    pub async fn suggested_page(&self, lang: &str, cursor: Option<&str>, limit: u32) -> Result<SuggestedPage> {
        let token = self.require_bearer()?;
        let v = self
            .sidebar_json(Endpoint::SuggestionsPage {
                lang: lang.into(),
                cursor: cursor.map(str::to_string),
                limit,
                token,
            })
            .await?;
        Ok(suggested_page(&v))
    }

    /// The livestreams Kick suggests to the signed-in user.
    pub async fn suggested_livestreams(&self, lang: &str) -> Result<Vec<SideChannel>> {
        let token = self.require_bearer()?;
        Ok(suggested(&self.sidebar_json(Endpoint::SidebarSuggestions { lang: lang.into(), token }).await?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_followed_page() {
        let v: Value = serde_json::from_str(
            r#"{"channels":[
                {"channel_id":1,"is_live":true,"profile_picture":"p","channel_slug":"eray","viewer_count":13900,"show_view_count":true,"category_name":"Just Chatting","user_username":"Eray","session_title":"t"},
                {"channel_id":2,"is_live":false,"profile_picture":null,"channel_slug":"hilalq","viewer_count":0,"show_view_count":true,"category_name":"x","user_username":"HilalQ"},
                {"channel_id":3,"is_live":true,"channel_slug":"hidden","viewer_count":5,"show_view_count":false,"user_username":"Hidden"}
            ],"nextCursor":25}"#,
        )
        .unwrap();
        let p = followed_page(&v);
        assert_eq!(p.next, Some(25));
        assert_eq!(p.channels.len(), 3);
        assert_eq!(p.channels[0].name, "Eray");
        assert_eq!(p.channels[0].viewers, Some(13900));
        assert_eq!(p.channels[1].category, None);
        assert!(!p.channels[1].live);
        // Shown even when the channel asks to hide it.
        assert_eq!(p.channels[2].viewers, Some(5));
        assert_eq!(followed_page(&serde_json::json!({"channels": []})).next, None);
    }

    #[test]
    fn reads_the_moderated_list() {
        let v: Value = serde_json::from_str(
            r#"{"status":{"code":200},"data":{"channels":[
                {"channel_id":1,"is_live":false,"channel_slug":"efes","user_username":"Efes"},
                {"channel_id":2,"is_live":true,"channel_slug":"jahrein","user_username":"Jahrein","viewer_count":900,"category_name":"Just Chatting"},
                {"channel_id":3,"is_live":true,"channel_slug":"eray","user_username":"Eray","viewer_count":13900},
                {"channel_id":4,"channel_slug":"1all","user_username":"1ALL"},
                {"channel_id":1,"channel_slug":"EFES","user_username":"Efes"}]}}"#,
        )
        .unwrap();
        let names: Vec<String> = moderated(&v).into_iter().map(|c| c.name).collect();
        assert_eq!(names, ["Eray", "Jahrein", "1ALL", "Efes"]);
    }

    #[test]
    fn reads_similar_and_suggested() {
        let v: Value = serde_json::from_str(
            r#"{"data":{"channels":[{"id":9,"slug":"chips","username":"Chips","profile_pic":"a",
                "livestream":{"category":{"id":1,"name":"Just Chatting","slug":"j"},"is_mature":false,"show_view_count":true,
                "thumbnail":{"src":"th","srcset":""},"title":"hi","viewer_count":9300}}]},"message":"ok"}"#,
        )
        .unwrap();
        let s = similar(&v);
        assert_eq!(s.len(), 1);
        assert_eq!((s[0].id, s[0].viewers, s[0].thumbnail.as_deref()), (9, Some(9300), Some("th")));
        let v: Value = serde_json::from_str(
            r#"{"data":{"livestreams":[{"channel":{"id":4,"profile_pic":"p","slug":"servonis","username":"Servonis"},
                "viewer_count":10,"show_view_count":true,"category":{"id":2,"name":"GTA VI","slug":"g"},"title":"x",
                "thumbnail":{"src":"t"}}]}}"#,
        )
        .unwrap();
        let s = suggested(&v);
        assert_eq!((s[0].slug.as_str(), s[0].category.as_deref(), s[0].live), ("servonis", Some("GTA VI"), true));
        assert_eq!(suggested_page(&v).next, None);
        let v = serde_json::json!({"data": {"livestreams": [], "pagination": {"next_cursor": "abc"}}});
        assert_eq!(suggested_page(&v).next.as_deref(), Some("abc"));
    }
}

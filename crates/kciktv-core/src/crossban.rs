//! Cross-ban: banning one user in every channel the signed-in user moderates, at once.

use crate::api::KickApi;
use crate::error::Result;
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// The pause between two bans (Kick's rate limit).
const GAP: Duration = Duration::from_millis(250);

/// The reason written with each ban.
pub fn reason(origin: &str, by: &str) -> String {
    reason_with("", origin, by, true)
}

/// The moderator's `note` first (none when blank), then "Automated by KCIKTV" when `credit`.
pub fn reason_with(note: &str, origin: &str, by: &str, credit: bool) -> String {
    let note = note.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::new();
    if !note.is_empty() {
        out.push_str(&note);
        if !note.ends_with(['.', '!', '?', '…']) {
            out.push('.');
        }
        out.push(' ');
    }
    out.push_str(&format!("Cross-Ban. Ban origin is {origin}. Banned by {by}."));
    if credit {
        out.push_str(" Automated by KCIKTV");
    }
    out
}

/// A channel the user may ban in.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModChannel {
    pub slug: String,
    /// The name as Kick shows it.
    pub name: String,
    pub profile_picture: Option<String>,
    /// The user's own channel (not as a moderator).
    pub owner: bool,
}

/// A channel in Kick's list: its slug, and its name and picture when given.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Candidate {
    pub slug: String,
    pub name: Option<String>,
    pub profile_picture: Option<String>,
}

/// What a ban in one channel came to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "error", rename_all = "snake_case")]
pub enum BanOutcome {
    Banned,
    /// Banned there before.
    Already,
    Failed(String),
}

/// Channels from `api/internal/v1/user/moderators` (`{"data": {"channels": [{"channel_slug", …}]}}`).
/// Undocumented, so lists and fields are also looked for where Kick puts them elsewhere.
pub fn candidates_from_moderators(v: &serde_json::Value) -> Vec<Candidate> {
    use serde_json::Value;
    fn at<'a>(v: &'a Value, path: &str) -> Option<&'a str> {
        let mut cur = v;
        for key in path.split('.') {
            cur = cur.get(key)?;
        }
        cur.as_str().filter(|s| !s.trim().is_empty())
    }
    fn first<'a>(v: &'a Value, paths: &[&str]) -> Option<&'a str> {
        paths.iter().find_map(|p| at(v, p))
    }
    let items = match v {
        Value::Array(a) => a.as_slice(),
        _ => ["data", "channels", "moderated_channels"]
            .iter()
            .find_map(|k| v.get(k).and_then(Value::as_array))
            .map(Vec::as_slice)
            .or_else(|| v.get("data").and_then(|d| d.get("channels")).and_then(Value::as_array).map(Vec::as_slice))
            .unwrap_or(&[]),
    };
    items
        .iter()
        .filter_map(|item| {
            let slug = first(item, &["slug", "channel_slug", "channel.slug", "user.slug", "channel.user.slug"])?;
            Some(Candidate {
                slug: slug.to_ascii_lowercase(),
                name: first(
                    item,
                    &["user_username", "username", "user.username", "channel.user.username", "channel.username", "name"],
                )
                .map(str::to_string),
                profile_picture: first(
                    item,
                    &["profile_pic", "profile_picture", "user.profile_pic", "channel.user.profile_pic", "channel.profile_picture"],
                )
                .map(str::to_string),
            })
        })
        .collect()
}

/// `candidates` as channels to ban in (duplicates once, the user's own marked), theirs first, then by name.
pub fn mod_channels(candidates: Vec<Candidate>, own: &str) -> Vec<ModChannel> {
    let mut out: Vec<ModChannel> = Vec::new();
    for c in candidates {
        let slug = c.slug.trim().to_ascii_lowercase();
        if slug.is_empty() || out.iter().any(|o| o.slug == slug) {
            continue;
        }
        out.push(ModChannel {
            name: c.name.filter(|n| !n.is_empty()).unwrap_or_else(|| slug.clone()),
            owner: !own.is_empty() && slug.eq_ignore_ascii_case(own),
            slug,
            profile_picture: c.profile_picture,
        });
    }
    out.sort_by(|a, b| b.owner.cmp(&a.owner).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    out
}

impl KickApi {
    /// The channels the user moderates; `own` (the user's channel slug) is marked theirs.
    pub async fn moderated_list(&self, own: &str) -> Result<Vec<ModChannel>> {
        let v = self.user_moderators_raw().await?;
        Ok(mod_channels(candidates_from_moderators(&v), own))
    }

    /// Bans `username` permanently in `slug` with `reason`.
    pub async fn cross_ban_one(&self, slug: &str, username: &str, reason: &str) -> BanOutcome {
        match self.ban_user(slug, username, Some(reason)).await {
            Ok(()) => BanOutcome::Banned,
            Err(e) => {
                let text = e.to_string();
                if text.to_ascii_lowercase().contains("already") {
                    BanOutcome::Already
                } else {
                    BanOutcome::Failed(text)
                }
            }
        }
    }

    /// Bans `username` permanently in each of `slugs`, one at a time; `done(slug, outcome)` after each.
    pub async fn cross_ban(
        &self,
        slugs: &[String],
        username: &str,
        reason: &str,
        mut done: impl FnMut(&str, &BanOutcome),
    ) -> Vec<(String, BanOutcome)> {
        let mut out = Vec::new();
        for (i, slug) in slugs.iter().enumerate() {
            if i > 0 {
                tokio::time::sleep(GAP).await;
            }
            let outcome = self.cross_ban_one(slug, username, reason).await;
            done(slug, &outcome);
            out.push((slug.clone(), outcome));
        }
        out
    }

    /// Says in `origin`'s chat what the cross-ban did (`text`, in the user's words), as the signed-in user.
    pub async fn cross_ban_notice(&self, origin: &str, text: &str) -> Result<()> {
        let chatroom = self
            .channel(origin)
            .await?
            .chatroom
            .map(|c| c.id)
            .ok_or_else(|| crate::error::Error::Decode(format!("no chatroom for {origin}")))?;
        tokio::time::sleep(GAP).await;
        self.send_chat_message(chatroom, text, None).await.map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_moderators_answer_loosely() {
        let v: serde_json::Value = serde_json::from_str(
            r#"{"data":[{"id":1,"slug":"Jahrein","user":{"username":"Jahrein","profile_pic":"p"}},{"channel":{"slug":"eddie","user":{"username":"Eddie"}}},{"id":3}]}"#,
        )
        .unwrap();
        let c = candidates_from_moderators(&v);
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].slug, "jahrein");
        assert_eq!(c[0].name.as_deref(), Some("Jahrein"));
        assert_eq!(c[0].profile_picture.as_deref(), Some("p"));
        assert_eq!(c[1].slug, "eddie");
        assert_eq!(c[1].name.as_deref(), Some("Eddie"));
        let list: serde_json::Value = serde_json::from_str(r#"[{"channel_slug":"a"}]"#).unwrap();
        assert_eq!(candidates_from_moderators(&list)[0].slug, "a");
    }

    #[test]
    fn reads_kicks_answer() {
        let v: serde_json::Value = serde_json::from_str(
            r#"{"status":{"error":false,"message":"OK","code":200},"data":{"channels":[
                {"channel_id":1000001,"is_live":false,"profile_picture":"https:\/\/files.kick.com\/a.webp","channel_slug":"fiko","viewer_count":0,"user_username":"Fiko","session_title":null},
                {"channel_id":1000002,"is_live":false,"profile_picture":null,"channel_slug":"loopcat","user_username":"loopcat"},
                {"channel_id":1000003,"channel_slug":"1one","user_username":"1ONE"}]}}"#,
        )
        .unwrap();
        let list = mod_channels(candidates_from_moderators(&v), "loopcat");
        let names: Vec<&str> = list.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["loopcat", "1ONE", "Fiko"]);
        assert!(list[0].owner && !list[1].owner);
        assert_eq!(list[2].slug, "fiko");
        assert_eq!(list[2].profile_picture.as_deref(), Some("https://files.kick.com/a.webp"));
    }

    #[test]
    fn the_reason() {
        assert_eq!(
            reason("Jahrein", "Jahrein"),
            "Cross-Ban. Ban origin is Jahrein. Banned by Jahrein. Automated by KCIKTV"
        );
    }

    #[test]
    fn the_reason_with_a_note() {
        assert_eq!(
            reason_with("  spam   bot ", "Jahrein", "Mod", true),
            "spam bot. Cross-Ban. Ban origin is Jahrein. Banned by Mod. Automated by KCIKTV"
        );
        assert_eq!(
            reason_with("Irkçılık!", "Jahrein", "Mod", false),
            "Irkçılık! Cross-Ban. Ban origin is Jahrein. Banned by Mod."
        );
        assert_eq!(reason_with(" ", "A", "B", false), "Cross-Ban. Ban origin is A. Banned by B.");
    }

    #[test]
    fn outcomes_as_json() {
        assert_eq!(serde_json::to_string(&BanOutcome::Banned).unwrap(), r#"{"kind":"banned"}"#);
        assert_eq!(
            serde_json::to_string(&BanOutcome::Failed("x".into())).unwrap(),
            r#"{"kind":"failed","error":"x"}"#
        );
    }
}

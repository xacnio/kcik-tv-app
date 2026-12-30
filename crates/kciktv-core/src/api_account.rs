//! Account calls for the desktop app: the signed-in user, the TV-link sign-in exchange and
//! sending chat messages. An extra `impl KickApi` next to [`crate::api`].

use crate::api::KickApi;
use crate::endpoints::Endpoint;
use crate::error::{Error, Result};
use crate::http::{KICK_BASE, Request};
use crate::models::chat::ChatMessage;
use crate::models::de;
use serde::{Deserialize, Serialize};

/// kick.com `api/v1/user`: who the token belongs to.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KickUser {
    #[serde(deserialize_with = "de::opt_i64")]
    pub id: Option<i64>,
    #[serde(deserialize_with = "de::opt_string")]
    pub username: Option<String>,
    #[serde(alias = "profile_pic", alias = "profile_picture", deserialize_with = "de::opt_string")]
    pub profilepic: Option<String>,
    #[serde(deserialize_with = "de::opt")]
    pub streamer_channel: Option<StreamerChannel>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StreamerChannel {
    #[serde(deserialize_with = "de::opt_i64")]
    pub id: Option<i64>,
    #[serde(deserialize_with = "de::opt_string")]
    pub slug: Option<String>,
}

impl KickUser {
    /// The user's own channel slug (the username when Kick sends no channel).
    pub fn channel_slug(&self) -> String {
        self.streamer_channel
            .as_ref()
            .and_then(|c| c.slug.clone())
            .filter(|s| !s.is_empty())
            .or_else(|| self.username.as_ref().map(|u| u.to_lowercase()))
            .unwrap_or_default()
    }
}

/// The message a reply answers, as [`KickApi::send_chat_message`] sends it.
#[derive(Debug, Clone, PartialEq)]
pub struct ReplyTarget {
    pub message_id: String,
    pub content: String,
    pub sender_id: i64,
    pub sender_username: String,
}

/// Body of `api/v2/messages/send/{chatroom}`: a plain message, or a `reply` with the original in `metadata`.
pub fn send_message_body(content: &str, message_ref: &str, reply: Option<&ReplyTarget>) -> String {
    let mut body = serde_json::json!({
        "content": content,
        "type": if reply.is_some() { "reply" } else { "message" },
        "message_ref": message_ref,
    });
    if let Some(r) = reply {
        body["metadata"] = serde_json::json!({
            "original_message": { "id": r.message_id, "content": r.content },
            "original_sender": { "id": r.sender_id, "username": r.sender_username },
        });
    }
    body.to_string()
}

/// Kick's error text from a failed send (`{"status":{"message":"..."}}`), else the status.
fn send_error(status: u16, body: &str) -> String {
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| {
            v.pointer("/status/message")
                .or_else(|| v.get("message"))
                .and_then(|m| m.as_str())
                .map(str::to_string)
        })
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| format!("HTTP {status}"))
}

/// The static headers of Kick's TV app for the link exchange.
const TV_AUTH: (&str, &str) = ("x-kick-auth", "pancho_moiqwmiodwqn89du180e9j1920ej190ej12");
const TV_KS: (&str, &str) = ("x-ks-token", "d7f48984-086b-4694-8e65-bd2b8e2fc0c");

/// The page a phone or browser opens to approve a TV sign-in.
pub fn tv_login_url(uuid: &str, code: &str) -> String {
    format!("https://kick.com/tv/login?uuid={uuid}&code={code}")
}

impl KickApi {
    /// The user a token belongs to (`Bearer ` optional); a 401 means the token is dead.
    pub async fn user_for_token(&self, token: &str) -> Result<KickUser> {
        let t = token.trim();
        let bearer = if t.starts_with("Bearer ") { t.to_string() } else { format!("Bearer {t}") };
        self.http().send(Endpoint::GetUser { token: bearer }.request()).await?.into_json()
    }

    /// The signed-in user (with this api's token).
    pub async fn me(&self) -> Result<KickUser> {
        let token = self.token().ok_or_else(|| Error::Config("not signed in".into()))?;
        self.user_for_token(&token).await
    }

    /// After `SetupTvEvent` on `tv-setup-{uuid}`: trades the TV link's uuid and 6-digit code for a token (no `Bearer `).
    pub async fn tv_link_authenticate(&self, uuid: &str, code: &str) -> Result<String> {
        let url = format!("{KICK_BASE}api/tv/link/authenticate/{}", urlencoding::encode(uuid));
        let req = Request::post(url)
            .header(TV_AUTH.0, TV_AUTH.1)
            .header(TV_KS.0, TV_KS.1)
            .json(serde_json::json!({ "key": code }).to_string());
        let value: serde_json::Value = self.http().send(req).await?.into_json()?;
        value
            .get("token")
            .and_then(|t| t.as_str())
            .filter(|t| !t.is_empty())
            .map(str::to_string)
            .ok_or_else(|| Error::Decode("no token in the TV link answer".into()))
    }

    /// Returns Kick's echo when it decodes; a refusal is [`Error::Other`] with Kick's text.
    pub async fn send_chat_message(&self, chatroom_id: i64, content: &str, reply: Option<&ReplyTarget>) -> Result<Option<ChatMessage>> {
        let message_ref = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis().to_string())
            .unwrap_or_default();
        self.send_chat_message_with_ref(chatroom_id, content, reply, &message_ref).await
    }

    /// With a `message_ref` the socket echo carries back ([`ChatMessage::message_ref`]) to match a local line.
    pub async fn send_chat_message_with_ref(
        &self,
        chatroom_id: i64,
        content: &str,
        reply: Option<&ReplyTarget>,
        message_ref: &str,
    ) -> Result<Option<ChatMessage>> {
        let token = self.token().ok_or_else(|| Error::Config("not signed in".into()))?;
        let body = send_message_body(content, message_ref, reply);
        let reply = self.http().send(Endpoint::SendChatMessage { token: format!("Bearer {token}"), chatroom_id, body }.request()).await?;
        if !reply.is_success() {
            return Err(Error::Other(send_error(reply.status, &reply.body)));
        }
        let value: serde_json::Value = serde_json::from_str(&reply.body).unwrap_or_default();
        Ok(value.get("data").and_then(|d| serde_json::from_value::<ChatMessage>(d.clone()).ok()).filter(ChatMessage::is_displayable))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn send_body_matches_the_app() {
        let plain: serde_json::Value = serde_json::from_str(&send_message_body("hi", "1", None)).unwrap();
        assert_eq!(plain, serde_json::json!({"content": "hi", "type": "message", "message_ref": "1"}));
        let r = ReplyTarget { message_id: "m".into(), content: "yo".into(), sender_id: 7, sender_username: "bob".into() };
        let reply: serde_json::Value = serde_json::from_str(&send_message_body("@bob hi", "2", Some(&r))).unwrap();
        assert_eq!(reply["type"], "reply");
        assert_eq!(reply["metadata"]["original_message"]["id"], "m");
        assert_eq!(reply["metadata"]["original_sender"]["username"], "bob");
    }

    #[test]
    fn user_and_errors_decode() {
        let u: KickUser = serde_json::from_str(r#"{"id":"5","username":"Bob","profilepic":"p","streamer_channel":{"slug":"bob-1"}}"#).unwrap();
        assert_eq!(u.id, Some(5));
        assert_eq!(u.channel_slug(), "bob-1");
        let u: KickUser = serde_json::from_str(r#"{"id":5,"username":"Bob","streamer_channel":null}"#).unwrap();
        assert_eq!(u.channel_slug(), "bob");
        assert_eq!(send_error(400, r#"{"status":{"message":"Slow mode"}}"#), "Slow mode");
        assert_eq!(send_error(500, "oops"), "HTTP 500");
        assert_eq!(tv_login_url("U", "123456"), "https://kick.com/tv/login?uuid=U&code=123456");
    }
}

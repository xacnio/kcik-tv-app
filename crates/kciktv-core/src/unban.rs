//! A channel's pending unban requests (appeals) from web.kick.com `v1/channels/{id}/unban-requests`, and
//! approving or rejecting one.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::api::KickApi;
use crate::endpoints::Endpoint;
use crate::error::{Error, Result};

/// One appeal.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct UnbanRequest {
    pub id: String,
    pub channel_id: i64,
    pub user_id: i64,
    pub username: String,
    pub avatar: String,
    /// What the user wrote.
    pub reason: String,
    /// pending, approved or rejected.
    pub status: String,
    /// When the appeal was made (ISO 8601).
    pub created_at: String,
    /// The ban: when, by whom, why, and whether it is for good.
    pub banned_at: String,
    pub banned_by: String,
    pub banned_by_avatar: String,
    pub ban_reason: String,
    pub permanent: bool,
}

/// A page of appeals.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct UnbanPage {
    pub requests: Vec<UnbanRequest>,
    /// The next page's cursor (None: the last page).
    pub next: Option<String>,
    /// How many are waiting in all.
    pub total_open: i64,
}

fn s(v: &Value, key: &str) -> String {
    match &v[key] {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

fn request(v: &Value) -> Option<UnbanRequest> {
    let id = s(v, "id");
    if id.is_empty() {
        return None;
    }
    let user = &v["user"];
    let ban = &v["ban"];
    let by = &v["banned_by"];
    Some(UnbanRequest {
        id,
        channel_id: v["channel_id"].as_i64().unwrap_or_default(),
        user_id: user["id"].as_i64().unwrap_or_default(),
        username: s(user, "username"),
        avatar: s(user, "profile_picture"),
        reason: s(v, "reason"),
        status: s(v, "status"),
        created_at: s(v, "created_at"),
        banned_at: s(ban, "created_at"),
        banned_by: s(by, "username"),
        banned_by_avatar: s(by, "profile_picture"),
        ban_reason: s(ban, "reason"),
        permanent: ban["permanent"].as_bool().unwrap_or_default(),
    })
}

/// Reads a page of `GET v1/channels/{id}/unban-requests`.
pub fn unban_page(v: &Value) -> UnbanPage {
    let data = &v["data"];
    UnbanPage {
        requests: data["requests"]
            .as_array()
            .map(|list| list.iter().filter_map(request).collect())
            .unwrap_or_default(),
        next: data["next_cursor"]
            .as_str()
            .filter(|c| !c.is_empty())
            .map(str::to_string),
        total_open: data["total_open"].as_i64().unwrap_or_default(),
    }
}

impl KickApi {
    /// `cursor` comes from the previous page; `username` filters to one user like the dashboard search.
    pub async fn unban_requests(
        &self,
        channel_id: i64,
        cursor: Option<&str>,
        username: Option<&str>,
    ) -> Result<UnbanPage> {
        let token = self.require_bearer()?;
        let r = self
            .http()
            .send(
                Endpoint::UnbanRequests {
                    channel_id,
                    cursor: cursor.map(str::to_string),
                    username: username.filter(|u| !u.trim().is_empty()).map(|u| u.trim().to_string()),
                    token,
                }
                .request(),
            )
            .await?;
        if !r.is_success() {
            return Err(Error::Status { status: r.status, body: r.body });
        }
        Ok(unban_page(&r.json()?))
    }

    /// Approves (the ban is lifted) or rejects an appeal.
    pub async fn resolve_unban_request(&self, channel_id: i64, request_id: &str, approve: bool) -> Result<()> {
        let token = self.require_bearer()?;
        let body = serde_json::json!({ "status": if approve { "approved" } else { "rejected" } }).to_string();
        let r = self
            .http()
            .send(
                Endpoint::ResolveUnbanRequest {
                    channel_id,
                    request_id: request_id.to_string(),
                    token,
                    body,
                }
                .request(),
            )
            .await?;
        if !r.is_success() {
            return Err(Error::Status { status: r.status, body: r.body });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_page_of_appeals() {
        let v: Value = serde_json::from_str(
            r#"{"data":{"next_cursor":"abc","total_open":427,"requests":[
                {"id":"01J","channel_id":7,"created_at":"2026-09-01T10:00:00Z","reason":"sorry","status":"pending",
                 "user":{"id":5,"username":"web","profile_picture":"https://p/u.png"},
                 "banned_by":{"id":9,"username":"mod","profile_picture":""},
                 "ban":{"created_at":"2026-02-22T17:24:00Z","permanent":true,"reason":"spam"}},
                {"channel_id":7}
            ]},"message":"ok"}"#,
        )
        .unwrap();
        let page = unban_page(&v);
        assert_eq!(page.total_open, 427);
        assert_eq!(page.next.as_deref(), Some("abc"));
        assert_eq!(page.requests.len(), 1, "one without an id is left out");
        let r = &page.requests[0];
        assert_eq!((r.id.as_str(), r.user_id, r.username.as_str()), ("01J", 5, "web"));
        assert_eq!((r.banned_by.as_str(), r.ban_reason.as_str(), r.permanent), ("mod", "spam", true));
        assert_eq!(r.reason, "sorry");
        let last: Value = serde_json::from_str(r#"{"data":{"next_cursor":"","requests":[],"total_open":0}}"#).unwrap();
        assert_eq!(unban_page(&last).next, None);
    }
}

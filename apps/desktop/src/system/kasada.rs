//! Kick calls behind Kasada, through the browser bridge in [`crate::system::webview`]: [`install`] retries
//! Kasada-challenged requests (429 with `x-kpsdk-*`) through it, and [`mobile_login`] signs in like Android.

use crate::system::webview;
use kciktv_core::http::{ChallengeRelay, Header, HttpReply, RelayFuture, Request};
use std::sync::{Arc, Once};

struct Relay;

impl ChallengeRelay for Relay {
    fn relay(&self, req: Request) -> RelayFuture {
        Box::pin(async move {
            let method = format!("{:?}", req.method).to_uppercase();
            let url = req.full_url();
            let reply = webview::kasada_fetch(&method, &url, req.headers.clone(), req.body.clone())
                .await
                .map_err(kciktv_core::Error::Other)?;
            if reply.is_kasada_challenge() {
                log::warn!("Kasada challenged {method} {url} in the browser too");
            }
            Ok(HttpReply {
                status: reply.status,
                headers: reply
                    .headers
                    .into_iter()
                    .map(|(name, value)| Header { name, value })
                    .collect(),
                body: reply.body,
            })
        })
    }
}

/// Lets the shared HTTP client fall back to the bridge (once, at start).
pub fn install() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| crate::system::rt::http().set_challenge_relay(Some(Arc::new(Relay))));
}

const LOGIN_URL: &str = "https://kick.com/mobile/login";

/// How `mobile/login` answered.
#[derive(Debug, Clone, PartialEq)]
pub enum Login {
    /// Signed in: the token (without `Bearer `).
    Token(String),
    /// The account has an authenticator app: send again with its code.
    TwoFactor,
    /// Kick emailed a code: send again with it.
    EmailCode,
    /// Wrong email/username, password or code; Kick's own message when it gave one.
    Invalid(Option<String>),
    /// Too many attempts (Kick's own limit); seconds to wait when Kick said.
    RateLimited(Option<u64>),
    /// Kasada still refused the request (the bridge couldn't pass it).
    Blocked,
    /// Anything else: the status and Kick's message.
    Failed(u16, Option<String>),
}

/// `POST kick.com/mobile/login` with Android's body and headers; `code` is the 2FA or emailed code on round two.
pub async fn mobile_login(
    email: &str,
    password: &str,
    code: Option<&str>,
) -> Result<Login, String> {
    // Sign out in the page first: an earlier sign-in's session must not interfere.
    webview::forget_session();
    // Android fetches `sanctum/csrf` first: it sets the XSRF-TOKEN cookie the login checks (sent back as
    // X-XSRF-TOKEN).
    if let Err(e) =
        webview::kasada_fetch("GET", "https://kick.com/sanctum/csrf", vec![accept()], None).await
    {
        log::debug!("sanctum/csrf: {e}");
    }
    let mut body =
        serde_json::json!({ "email": email, "password": password, "isMobileRequest": true });
    if let Some(code) = code {
        body["one_time_password"] = serde_json::Value::String(code.to_string());
    }
    let headers = vec![
        ("Content-Type".to_string(), "application/json".to_string()),
        accept(),
    ];
    let reply = webview::kasada_fetch("POST", LOGIN_URL, headers, Some(body.to_string())).await?;
    if reply.is_success() {
        log::info!("mobile/login answered {}", reply.status);
    } else {
        // Never log the token: only failures are logged with their body.
        log::info!(
            "mobile/login answered {}: {}",
            reply.status,
            reply.body.chars().take(300).collect::<String>()
        );
    }
    let login = classify(
        reply.status,
        reply.is_kasada_challenge(),
        reply.header("retry-after"),
        &reply.body,
    );
    if matches!(login, Login::Token(_)) {
        // The app keeps the token (encrypted); the browser profile does not.
        webview::forget_session();
    }
    Ok(login)
}

fn accept() -> (String, String) {
    ("Accept".to_string(), "application/json".to_string())
}

/// Kick's message in an error body: `message`, `error`, or the first of `errors`.
fn message(body: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let text = v
        .get("message")
        .and_then(|m| m.as_str())
        .or_else(|| v.get("error").and_then(|m| m.as_str()))
        .or_else(|| {
            v.get("errors")?
                .as_object()?
                .values()
                .next()?
                .as_array()?
                .first()?
                .as_str()
        })?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

fn classify(status: u16, challenged: bool, retry_after: Option<&str>, body: &str) -> Login {
    let compact: String = body.chars().filter(|c| !c.is_whitespace()).collect();
    match status {
        200..=299 => {
            // Android's checks, on the raw text.
            if compact.contains("\"otp_required\":true") {
                return Login::EmailCode;
            }
            if compact.contains("\"2fa_required\":true") {
                return Login::TwoFactor;
            }
            let token = serde_json::from_str::<serde_json::Value>(body)
                .ok()
                .and_then(|v| {
                    v.get("token")
                        .and_then(|t| t.as_str())
                        .map(|t| t.trim().to_string())
                })
                .filter(|t| !t.is_empty());
            match token {
                Some(t) => Login::Token(t),
                None => Login::Failed(status, message(body)),
            }
        }
        429 if challenged || body.contains("blocked by security policy") => Login::Blocked,
        429 => Login::RateLimited(retry_after.and_then(|s| s.trim().parse().ok())),
        401 | 403 | 422 => Login::Invalid(message(body)),
        _ => Login::Failed(status, message(body)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_answers() {
        assert_eq!(
            classify(200, false, None, r#"{"token":"12|abc","user":{}}"#),
            Login::Token("12|abc".into())
        );
        assert_eq!(
            classify(200, false, None, r#"{"2fa_required": true}"#),
            Login::TwoFactor
        );
        assert_eq!(
            classify(200, false, None, r#"{"otp_required":true}"#),
            Login::EmailCode
        );
        assert_eq!(
            classify(
                422,
                false,
                None,
                r#"{"message":"Bad","errors":{"email":["These credentials do not match."]}}"#
            ),
            Login::Invalid(Some("Bad".into()))
        );
        assert_eq!(
            classify(422, false, None, r#"{"errors":{"email":["Nope."]}}"#),
            Login::Invalid(Some("Nope.".into()))
        );
        assert_eq!(classify(429, true, None, ""), Login::Blocked);
        assert_eq!(
            classify(429, false, Some("60"), "{}"),
            Login::RateLimited(Some(60))
        );
        assert_eq!(classify(500, false, None, "oops"), Login::Failed(500, None));
        assert_eq!(classify(200, false, None, "{}"), Login::Failed(200, None));
    }
}

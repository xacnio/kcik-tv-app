//! Errors every core call can return.

#[derive(Debug, Clone, thiserror::Error)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Error))]
pub enum KickError {
    /// No connection, DNS, TLS or a timeout.
    #[error("network: {0}")]
    Network(String),
    #[error("timed out")]
    Timeout,
    /// Kick answered with a non-2xx status.
    #[error("HTTP {status}")]
    Status { status: u16, body: String },
    /// The answer was not what the model expects.
    #[error("decode: {0}")]
    Decode(String),
    /// A bad URL, proxy or argument.
    #[error("config: {0}")]
    Config(String),
    #[error("{0}")]
    Other(String),
}

impl KickError {
    pub(crate) fn from_reqwest(e: crate::http::net::Error) -> Self {
        if e.is_timeout() {
            KickError::Timeout
        } else if e.is_decode() {
            KickError::Decode(e.to_string())
        } else {
            // The source chain says why (DNS, refused, TLS); the top level only says "error sending request".
            let mut msg = e.to_string();
            let mut src = std::error::Error::source(&e);
            while let Some(s) = src {
                msg.push_str(": ");
                msg.push_str(&s.to_string());
                src = s.source();
            }
            KickError::Network(msg)
        }
    }

    pub fn status(&self) -> Option<u16> {
        match self {
            KickError::Status { status, .. } => Some(*status),
            _ => None,
        }
    }

    /// Region-withheld: 451, or a 403 with `{"error":"Page has been blocked in your country"}` (bot/rate 403s differ).
    pub fn is_region_blocked(&self) -> bool {
        match self {
            KickError::Status { status: 451, .. } => true,
            KickError::Status { status: 403, body } => region_block_body(body),
            _ => false,
        }
    }
}

/// Kick's own wording for a channel blocked in the caller's country.
pub(crate) fn region_block_body(body: &str) -> bool {
    let body = body.to_ascii_lowercase();
    body.contains("blocked in your country") || body.contains("not available in your country") || body.contains("content_unavailable")
}

pub type Error = KickError;

pub type Result<T, E = KickError> = std::result::Result<T, E>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn region_block_is_told_from_other_refusals() {
        let blocked = KickError::Status { status: 403, body: r#"{"error":"Page has been blocked in your country"}"#.into() };
        assert!(blocked.is_region_blocked());
        assert!(KickError::Status { status: 451, body: String::new() }.is_region_blocked());
        let bot = KickError::Status { status: 403, body: "<html>Just a moment...</html>".into() };
        assert!(!bot.is_region_blocked());
        assert!(!KickError::Status { status: 404, body: "blocked in your country".into() }.is_region_blocked());
    }
}

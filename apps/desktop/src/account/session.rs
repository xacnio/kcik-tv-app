//! Who is signed in: the Kick token and its user, read through [`token`] / [`user`]; changes redraw the
//! windows. The active token persists across runs in `session.bin`, sealed by the vault.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, RwLock};

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct User {
    pub id: i64,
    pub username: String,
    pub slug: String,
    pub avatar: String,
}

impl User {
    pub fn from_kick(u: &kciktv_core::api_account::KickUser) -> User {
        User {
            id: u.id.unwrap_or(0),
            username: u.username.clone().unwrap_or_default(),
            slug: u.channel_slug(),
            avatar: u.profilepic.clone().unwrap_or_default(),
        }
    }

    /// Their picture, or Kick's default for their name when they have none.
    pub fn picture(&self) -> String {
        crate::ui::images::avatar_or_default(&self.avatar, &self.username)
    }
}

#[derive(Default)]
struct State {
    /// As Kick wants it in Authorization: `Bearer …`.
    token: Option<String>,
    user: Option<User>,
}

static STATE: LazyLock<RwLock<State>> = LazyLock::new(Default::default);
/// Bumped on every sign-in and sign-out, so views can notice and reload.
static EPOCH: AtomicU64 = AtomicU64::new(0);

pub fn token() -> Option<String> {
    STATE.read().unwrap().token.clone()
}

/// The token without `Bearer ` (what the chat socket wants).
pub fn raw_token() -> Option<String> {
    token()
        .map(|t| {
            t.trim()
                .strip_prefix("Bearer ")
                .unwrap_or(t.trim())
                .to_string()
        })
        .filter(|t| !t.is_empty())
}

pub fn user() -> Option<User> {
    STATE.read().unwrap().user.clone()
}

pub fn signed_in() -> bool {
    STATE.read().unwrap().token.is_some()
}

/// Changes on every sign-in and sign-out.
pub fn epoch() -> u64 {
    EPOCH.load(Ordering::Relaxed)
}

pub fn set(token: Option<String>, user: Option<User>) {
    let mut state = STATE.write().unwrap();
    state.token = token.map(|t| {
        if t.trim().starts_with("Bearer ") {
            t.trim().to_string()
        } else {
            format!("Bearer {}", t.trim())
        }
    });
    state.user = user;
    EPOCH.fetch_add(1, Ordering::Relaxed);
}

pub fn set_user(user: Option<User>) {
    STATE.write().unwrap().user = user;
}

fn token_path() -> Option<std::path::PathBuf> {
    Some(crate::system::secret::config_dir()?.join("session.bin"))
}

/// The token in `session.bin`: sealed by the vault, or (`true`) in the pre-vault format.
fn decode_saved(bytes: &[u8]) -> Option<(String, bool)> {
    let (token, legacy) = match std::str::from_utf8(bytes)
        .ok()
        .filter(|t| crate::account::vault::is_sealed(t))
    {
        Some(text) => (
            crate::account::vault::open_str(crate::account::vault::purpose::SESSION, text)?,
            false,
        ),
        None => (
            String::from_utf8(crate::system::secret::legacy_open(bytes)?).ok()?,
            true,
        ),
    };
    Some((token, legacy)).filter(|(t, _)| !t.trim().is_empty())
}

/// The token saved by an earlier run, if it decrypts (a pre-vault token gets migrated).
pub fn load_saved_token() -> Option<String> {
    let bytes = std::fs::read(token_path()?).ok()?;
    let (token, legacy) = decode_saved(&bytes)?;
    if legacy {
        log::info!("moving the saved sign-in into the vault");
        save_token(&token);
    }
    Some(token)
}

pub fn save_token(token: &str) {
    let Some(path) = token_path() else { return };
    let Some(sealed) = crate::account::vault::seal_str(crate::account::vault::purpose::SESSION, token) else {
        log::warn!("the sign-in could not be encrypted (the vault is locked); it will not be kept");
        return;
    };
    if let Err(e) = crate::system::secret::write_private(&path, sealed.as_bytes()) {
        log::warn!("saving the sign-in failed: {e}");
    }
}

pub fn forget_saved_token() {
    if let Some(path) = token_path() {
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_token_formats() {
        crate::account::vault::open_for_tests();
        let sealed = crate::account::vault::seal_str(crate::account::vault::purpose::SESSION, "Bearer new").unwrap();
        assert_eq!(
            decode_saved(sealed.as_bytes()),
            Some(("Bearer new".to_string(), false))
        );
        // Pre-vault: DPAPI on Windows, as-is elsewhere; it gets migrated.
        #[cfg(windows)]
        let legacy = crate::system::secret::protect(b"Bearer old").unwrap();
        #[cfg(not(windows))]
        let legacy = b"Bearer old".to_vec();
        assert_eq!(
            decode_saved(&legacy),
            Some(("Bearer old".to_string(), true))
        );
        // Sealed for another purpose: not a session.
        let other = crate::account::vault::seal_str(crate::account::vault::purpose::PROXY_PASSWORD, "pw").unwrap();
        assert_eq!(decode_saved(other.as_bytes()), None);
    }
}

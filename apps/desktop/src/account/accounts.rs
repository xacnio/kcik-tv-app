//! Every Kick account signed in on this computer, for switching (Android's `accounts_json`). Kept in
//! `accounts.json` with each token sealed by the vault and bound to its user id.

use crate::account::session::{self, User};
use gpui::App;
use serde::{Deserialize, Serialize};
use std::sync::RwLock;

/// A saved account: the user and its token (`Bearer …`).
#[derive(Clone, Debug)]
pub struct Account {
    pub user: User,
    pub token: String,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Stored {
    user: User,
    /// Sealed by the vault (`kv1:…`; before the vault, DPAPI hex).
    token: String,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct AccountsFile {
    accounts: Vec<Stored>,
}

/// Loaded on first use once the vault is open; until then it reads as empty and nothing is written, so a
/// locked vault can never overwrite the file with nothing.
static ACCOUNTS: RwLock<Option<Vec<Account>>> = RwLock::new(None);

fn path() -> Option<std::path::PathBuf> {
    Some(crate::system::secret::config_dir()?.join("accounts.json"))
}

/// The accounts in `file` that open, and whether any used the pre-vault format.
fn decode(file: AccountsFile) -> (Vec<Account>, bool) {
    let mut legacy = false;
    let accounts = file
        .accounts
        .into_iter()
        .filter_map(|s| {
            let token = if crate::account::vault::is_sealed(&s.token) {
                crate::account::vault::open_str(&crate::account::vault::purpose::account(s.user.id), &s.token)?
            } else {
                legacy = true;
                crate::system::secret::legacy_open_string(&s.token)?
            };
            Some(Account {
                user: s.user,
                token: bearer(&token),
            })
            .filter(|a| !a.token.trim_start_matches("Bearer").trim().is_empty())
        })
        .collect();
    (accounts, legacy)
}

/// Runs `f` on the list, loading it first; `None` while the vault is locked.
fn with<R>(f: impl FnOnce(&mut Vec<Account>) -> R) -> Option<R> {
    if !crate::account::vault::is_open() {
        return None;
    }
    let mut guard = ACCOUNTS.write().unwrap();
    if guard.is_none() {
        let file: AccountsFile = path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        let (accounts, legacy) = decode(file);
        if legacy {
            log::info!("moving the saved accounts into the vault");
            save(&accounts);
        }
        *guard = Some(accounts);
    }
    Some(f(guard.as_mut().expect("loaded above")))
}

fn save(accounts: &[Account]) {
    let Some(path) = path() else { return };
    let mut stored = Vec::with_capacity(accounts.len());
    for a in accounts {
        // All or nothing: a list missing an account that didn't seal would lose it for good.
        let Some(token) =
            crate::account::vault::seal_str(&crate::account::vault::purpose::account(a.user.id), &a.token)
        else {
            log::warn!("the accounts could not be encrypted; not saved");
            return;
        };
        stored.push(Stored {
            user: a.user.clone(),
            token,
        });
    }
    let Ok(json) = serde_json::to_vec_pretty(&AccountsFile { accounts: stored }) else {
        return;
    };
    if let Err(e) = crate::system::secret::write_private(&path, &json) {
        log::warn!("saving the accounts failed: {e}");
    }
}

/// Forgets every saved account here and on disk (after a vault reset).
pub fn forget_all() {
    *ACCOUNTS.write().unwrap() = None;
    if let Some(path) = path() {
        let _ = std::fs::remove_file(path);
    }
}

fn bearer(token: &str) -> String {
    let t = token.trim();
    if t.starts_with("Bearer ") {
        t.to_string()
    } else {
        format!("Bearer {t}")
    }
}

fn same(a: &Account, user: &User, token: &str) -> bool {
    (user.id != 0 && a.user.id == user.id) || a.token == bearer(token)
}

/// Every saved account, in the order added.
pub fn list() -> Vec<Account> {
    with(|accounts| accounts.clone()).unwrap_or_default()
}

/// The saved user for `token`, if it's a saved account.
pub fn user_for_token(token: &str) -> Option<User> {
    let t = bearer(token);
    with(|accounts| {
        accounts
            .iter()
            .find(|a| a.token == t)
            .map(|a| a.user.clone())
    })
    .flatten()
}

/// Adds or updates the account, matched by user id, else by token.
pub fn remember(token: &str, user: &User) {
    if user.id == 0 {
        return;
    }
    let entry = Account {
        user: user.clone(),
        token: bearer(token),
    };
    with(|accounts| {
        match accounts.iter_mut().find(|a| same(a, user, token)) {
            Some(a) => *a = entry,
            None => accounts.push(entry),
        }
        save(accounts);
    });
}

fn forget(token: &str) {
    let t = bearer(token);
    with(|accounts| {
        accounts.retain(|a| a.token != t);
        save(accounts);
    });
}

/// Makes `token`/`user` the active account and redraws every view (chat reconnects on the next channel).
pub fn activate(token: &str, user: User, cx: &mut App) {
    let token = bearer(token);
    log::info!("signed in as {}", user.username);
    remember(&token, &user);
    session::set(Some(token.clone()), Some(user));
    session::save_token(&token);
    cx.refresh_windows();
}

/// Switches to a saved account; its token is checked again right away.
pub fn switch_to(user_id: i64, cx: &mut App) {
    let Some(account) = list().into_iter().find(|a| a.user.id == user_id) else {
        return;
    };
    if session::token().as_deref() == Some(account.token.as_str()) {
        return;
    }
    log::info!("switching to {}", account.user.username);
    session::set(Some(account.token.clone()), Some(account.user.clone()));
    session::save_token(&account.token);
    cx.refresh_windows();
    crate::pages::login::check_session(cx);
}

/// Removes a saved account; removing the active one signs it out and moves to the next.
pub fn remove(user_id: i64, cx: &mut App) {
    let Some(account) = list().into_iter().find(|a| a.user.id == user_id) else {
        return;
    };
    if session::token().as_deref() == Some(account.token.as_str()) {
        sign_out_active(cx);
    } else {
        forget(&account.token);
        cx.refresh_windows();
    }
}

/// Signs the active account out and forgets it; the next saved account, if any, takes over (as on Android).
pub fn sign_out_active(cx: &mut App) {
    if let Some(token) = session::token() {
        log::info!("signing out");
        forget(&token);
    }
    // The sign-in browser's cookies and Kasada state go too.
    crate::system::webview::clear_data();
    // The Blerp window was handed this account's Kick session.
    crate::system::webview::close_blerp();
    match list().into_iter().next() {
        Some(next) => {
            log::info!("switching to {}", next.user.username);
            session::set(Some(next.token.clone()), Some(next.user.clone()));
            session::save_token(&next.token);
            cx.refresh_windows();
            crate::pages::login::check_session(cx);
        }
        None => {
            session::set(None, None);
            session::forget_saved_token();
            cx.refresh_windows();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching() {
        let u = User {
            id: 5,
            username: "a".into(),
            ..Default::default()
        };
        let a = Account {
            user: u.clone(),
            token: "Bearer t".into(),
        };
        assert!(same(&a, &u, "x"));
        assert!(same(&a, &User::default(), "t"));
        assert!(!same(
            &a,
            &User {
                id: 6,
                ..Default::default()
            },
            "y"
        ));
        assert_eq!(bearer(" t "), "Bearer t");
    }

    #[test]
    fn decodes_sealed_and_legacy_tokens() {
        crate::account::vault::open_for_tests();
        let user = |id| User {
            id,
            username: format!("u{id}"),
            ..Default::default()
        };
        let sealed =
            crate::account::vault::seal_str(&crate::account::vault::purpose::account(1), "Bearer one").unwrap();
        #[cfg(windows)]
        let legacy = crate::system::secret::to_hex(&crate::system::secret::protect(b"two").unwrap());
        #[cfg(not(windows))]
        let legacy = crate::system::secret::to_hex(b"two");
        // Sealed for account 1, stored under account 3: refused.
        let swapped = sealed.clone();
        let file = AccountsFile {
            accounts: vec![
                Stored {
                    user: user(1),
                    token: sealed,
                },
                Stored {
                    user: user(2),
                    token: legacy,
                },
                Stored {
                    user: user(3),
                    token: swapped,
                },
            ],
        };
        let (accounts, legacy) = decode(file);
        assert!(legacy);
        let tokens: Vec<_> = accounts
            .iter()
            .map(|a| (a.user.id, a.token.as_str()))
            .collect();
        assert_eq!(tokens, vec![(1, "Bearer one"), (2, "Bearer two")]);
        let (_, legacy) = decode(AccountsFile {
            accounts: vec![Stored {
                user: user(1),
                token: crate::account::vault::seal_str(&crate::account::vault::purpose::account(1), "x").unwrap(),
            }],
        });
        assert!(!legacy);
    }
}

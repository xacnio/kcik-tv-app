//! Linux: the vault key in the Secret Service via the `keyring` crate (pure-Rust D-Bus). No user-presence
//! check exists here, so the app lock on Linux is the app password.

const SERVICE: &str = "KCIKTV";
const USER: &str = "vault-key";

fn entry() -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, USER).map_err(|e| format!("Secret Service: {e}"))
}

pub fn store_key(key: &[u8]) -> Result<(), String> {
    entry()?
        .set_secret(key)
        .map_err(|e| format!("Secret Service: {e}"))
}

pub fn load_key() -> Result<Option<Vec<u8>>, String> {
    match entry()?.get_secret() {
        Ok(bytes) => Ok(Some(bytes)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(format!("Secret Service: {e}")),
    }
}

pub fn delete_key() {
    if let Ok(entry) = entry() {
        let _ = entry.delete_credential();
    }
}

//! Every secret on disk is sealed with one random data key (DEK) via XChaCha20-Poly1305, its purpose as
//! associated data so sealed values can't be swapped. The OS keeps the DEK (DPAPI, Keychain, Secret Service)
//! unless the app lock wraps it; editing `vault.json` can only make it unreachable, and [`reset`] is the way out.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(windows)]
mod win;

use crate::system::secret::{config_dir, from_hex, to_hex, write_private};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};
use std::sync::RwLock;
use zeroize::Zeroizing;

const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 24;
/// Marks a value sealed by the vault (older files have DPAPI hex or plain text).
const PREFIX: &str = "kv1:";

/// What a sealed value is for: its associated data.
pub mod purpose {
    pub const SESSION: &str = "kciktv/session";
    pub const PROXY_PASSWORD: &str = "kciktv/proxy-password";
    /// The Blerp session's cookies.
    pub const BLERP_SESSION: &str = "kciktv/blerp-session";
    /// The WireGuard `.conf` (it holds the private key).
    pub const WIREGUARD: &str = "kciktv/wireguard-config";
    /// A caption translation service's API key, bound to the service.
    pub fn translate_key(engine: &str) -> String {
        format!("kciktv/translate-key:{engine}")
    }
    /// A saved account's token, bound to its user id.
    pub fn account(user_id: i64) -> String {
        format!("kciktv/account:{user_id}")
    }
    /// The key of an account's encrypted messages store, bound to its user id.
    pub fn messenger(user_id: i64) -> String {
        format!("kciktv/messenger:{user_id}")
    }
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(super) const WRAP_HELLO: &str = "kciktv/dek-hello";
    pub(super) const WRAP_PASSWORD: &str = "kciktv/dek-password";
}

/// A 256-bit key, wiped from memory when dropped.
#[derive(Clone)]
struct Key(Zeroizing<[u8; KEY_LEN]>);

impl Key {
    fn random() -> Result<Key, String> {
        let mut key = Zeroizing::new([0u8; KEY_LEN]);
        getrandom::fill(key.as_mut()).map_err(|e| format!("no randomness: {e}"))?;
        Ok(Key(key))
    }

    fn from_slice(bytes: &[u8]) -> Option<Key> {
        if bytes.len() != KEY_LEN {
            return None;
        }
        let mut key = Zeroizing::new([0u8; KEY_LEN]);
        key.copy_from_slice(bytes);
        Some(Key(key))
    }

    fn bytes(&self) -> &[u8] {
        self.0.as_ref()
    }

    /// The cipher wipes its copy of the key when dropped.
    fn cipher(&self) -> XChaCha20Poly1305 {
        XChaCha20Poly1305::new_from_slice(self.bytes()).expect("a 32-byte key")
    }
}

impl PartialEq for Key {
    fn eq(&self, other: &Key) -> bool {
        // Constant time: the comparison doesn't stop at the first differing byte.
        self.0
            .iter()
            .zip(other.0.iter())
            .fold(0u8, |acc, (a, b)| acc | (a ^ b))
            == 0
    }
}

fn random_bytes<const N: usize>() -> Result<[u8; N], String> {
    let mut out = [0u8; N];
    getrandom::fill(&mut out).map_err(|e| format!("no randomness: {e}"))?;
    Ok(out)
}

fn seal_with(key: &Key, purpose: &str, plain: &[u8]) -> Result<String, String> {
    let nonce: [u8; NONCE_LEN] = random_bytes()?;
    let sealed = key
        .cipher()
        .encrypt(
            &XNonce::from(nonce),
            Payload {
                msg: plain,
                aad: purpose.as_bytes(),
            },
        )
        .map_err(|_| "encryption failed".to_string())?;
    let mut out = Vec::with_capacity(NONCE_LEN + sealed.len());
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&sealed);
    Ok(format!("{PREFIX}{}", to_hex(&out)))
}

/// `None` for a wrong key, a wrong purpose or a damaged value.
fn open_with(key: &Key, purpose: &str, sealed: &str) -> Option<Zeroizing<Vec<u8>>> {
    let bytes = from_hex(sealed.trim().strip_prefix(PREFIX)?)?;
    if bytes.len() < NONCE_LEN + 16 {
        return None;
    }
    let (nonce, body) = bytes.split_at(NONCE_LEN);
    let nonce: [u8; NONCE_LEN] = nonce.try_into().ok()?;
    key.cipher()
        .decrypt(
            &XNonce::from(nonce),
            Payload {
                msg: body,
                aad: purpose.as_bytes(),
            },
        )
        .ok()
        .map(Zeroizing::new)
}

fn wrap(kek: &Key, label: &str, dek: &Key) -> Result<String, String> {
    seal_with(kek, label, dek.bytes())
}

fn unwrap(kek: &Key, label: &str, wrapped: &str) -> Option<Key> {
    Key::from_slice(&open_with(kek, label, wrapped)?)
}

/// Argon2id cost of the app password, kept with the wrap so it can change later.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
struct Cost {
    m_kib: u32,
    t: u32,
    p: u32,
}

/// 64 MiB, 3 passes: a fraction of a second here, very slow to guess at scale.
const PASSWORD_COST: Cost = Cost {
    m_kib: 64 * 1024,
    t: 3,
    p: 1,
};

fn password_kek(password: &str, salt: &[u8], cost: Cost) -> Result<Key, String> {
    use argon2::{Algorithm, Argon2, Params, Version};
    let params =
        Params::new(cost.m_kib, cost.t, cost.p, Some(KEY_LEN)).map_err(|e| e.to_string())?;
    let mut out = Zeroizing::new([0u8; KEY_LEN]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, out.as_mut())
        .map_err(|e| e.to_string())?;
    Ok(Key(out))
}

/// HKDF-SHA256 of a Hello signature: RSA PKCS#1 v1.5 signatures are deterministic, so it's a stable KEK.
#[cfg_attr(not(windows), allow(dead_code))]
fn hello_kek(signature: &[u8], salt: &[u8]) -> Key {
    let mut out = Zeroizing::new([0u8; KEY_LEN]);
    hkdf::Hkdf::<sha2::Sha256>::new(Some(salt), signature)
        .expand(b"kciktv vault: windows hello kek v1", out.as_mut())
        .expect("32 bytes is a valid HKDF-SHA256 length");
    Key(out)
}

/// Where the OS keeps the DEK while the lock doesn't wrap it alone.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Store {
    /// Nowhere: only the lock's wrap opens it.
    #[default]
    None,
    /// DPAPI, for the Windows user (`vault.key`).
    Dpapi,
    Keychain,
    /// GNOME Keyring, KWallet.
    SecretService,
    /// A 0600 file (no keyring was available); shown as a warning in Settings.
    File,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Method {
    #[default]
    Off,
    /// Windows Hello; on macOS Touch ID or the Mac password.
    Os,
    Password,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct HelloWrap {
    /// Signed by the Hello key on every unlock (hex).
    challenge: String,
    /// The HKDF salt (hex).
    salt: String,
    /// The DEK sealed with the key derived from the signature.
    key: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct PasswordWrap {
    salt: String,
    cost: Cost,
    key: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
struct VaultFile {
    version: u32,
    store: Store,
    method: Method,
    hello: Option<HelloWrap>,
    password: Option<PasswordWrap>,
    /// Lock after this many idle minutes (0: never).
    auto_lock_minutes: u32,
    /// Lock when the window is hidden to the tray.
    lock_on_hide: bool,
}

struct State {
    file: Option<VaultFile>,
    dek: Option<Key>,
}

static STATE: RwLock<State> = RwLock::new(State {
    file: None,
    dek: None,
});

fn file_path() -> Option<std::path::PathBuf> {
    Some(config_dir()?.join("vault.json"))
}

/// The DEK under DPAPI on Windows, or as-is (0600) where no keyring was found.
fn key_path() -> Option<std::path::PathBuf> {
    Some(config_dir()?.join("vault.key"))
}

fn write_file(file: &VaultFile) -> Result<(), String> {
    let path = file_path().ok_or("no config directory")?;
    let json = serde_json::to_vec_pretty(file).map_err(|e| e.to_string())?;
    write_private(&path, &json).map_err(|e| format!("saving vault.json failed: {e}"))?;
    STATE.write().unwrap().file = Some(file.clone());
    Ok(())
}

fn current_file() -> VaultFile {
    STATE.read().unwrap().file.clone().unwrap_or_default()
}

fn current_key() -> Option<Key> {
    STATE.read().unwrap().dek.clone()
}

/// Puts the DEK where the OS keeps it for this user; returns where it went.
fn store_os(key: &Key) -> Result<Store, String> {
    #[cfg(windows)]
    {
        let blob = crate::system::secret::protect(key.bytes()).ok_or("DPAPI refused to encrypt the key")?;
        let path = key_path().ok_or("no config directory")?;
        write_private(&path, &blob).map_err(|e| format!("saving vault.key failed: {e}"))?;
        Ok(Store::Dpapi)
    }
    #[cfg(target_os = "macos")]
    {
        mac::store_key(key.bytes())?;
        Ok(Store::Keychain)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        #[cfg(target_os = "linux")]
        match linux::store_key(key.bytes()) {
            Ok(()) => {
                if let Some(path) = key_path() {
                    let _ = std::fs::remove_file(path);
                }
                return Ok(Store::SecretService);
            }
            Err(e) => {
                log::warn!("vault: no Secret Service ({e}); keeping the key in a private file")
            }
        }
        store_file(key)?;
        Ok(Store::File)
    }
}

/// The key in a file only this user can read (no keyring): obscured, not protected.
#[cfg(not(any(windows, target_os = "macos")))]
fn store_file(key: &Key) -> Result<(), String> {
    let path = key_path().ok_or("no config directory")?;
    write_private(&path, Zeroizing::new(to_hex(key.bytes())).as_bytes())
        .map_err(|e| format!("saving vault.key failed: {e}"))
}

/// The DEK from where the OS keeps it; `Ok(None)` when it isn't there.
fn load_os(store: Store) -> Result<Option<Key>, String> {
    let from = |bytes: &[u8]| {
        Key::from_slice(bytes)
            .ok_or_else(|| "the stored key is damaged".to_string())
            .map(Some)
    };
    match store {
        Store::None => Ok(None),
        #[cfg(windows)]
        Store::Dpapi => {
            let Some(blob) = key_path().and_then(|p| std::fs::read(p).ok()) else {
                return Ok(None);
            };
            let plain = Zeroizing::new(
                crate::system::secret::unprotect(&blob)
                    .ok_or("DPAPI could not open the key (another Windows user or PC?)")?,
            );
            from(&plain)
        }
        #[cfg(target_os = "macos")]
        Store::Keychain => match mac::load_key()? {
            Some(bytes) => from(&Zeroizing::new(bytes)),
            None => Ok(None),
        },
        #[cfg(target_os = "linux")]
        Store::SecretService => match linux::load_key()? {
            Some(bytes) => from(&Zeroizing::new(bytes)),
            None => Ok(None),
        },
        Store::File => {
            let Some(text) = key_path()
                .and_then(|p| std::fs::read_to_string(p).ok())
                .map(Zeroizing::new)
            else {
                return Ok(None);
            };
            from(&Zeroizing::new(
                from_hex(&text).ok_or("vault.key is damaged")?,
            ))
        }
        #[allow(unreachable_patterns)]
        other => Err(format!(
            "the key was kept in {other:?}, which this system doesn't have"
        )),
    }
}

fn delete_os(store: Store) {
    match store {
        #[cfg(target_os = "macos")]
        Store::Keychain => mac::delete_key(),
        #[cfg(target_os = "linux")]
        Store::SecretService => linux::delete_key(),
        _ => {}
    }
    if let Some(path) = key_path() {
        let _ = std::fs::remove_file(path);
    }
}

/// How the vault came up.
#[derive(Clone, Debug, PartialEq)]
pub enum Start {
    /// The key is there: secrets open.
    Open,
    /// The app lock is on: nothing opens until [`unlock`].
    Locked,
    /// The key can't be reached (damaged file, another user's DPAPI, no keyring); [`reset`] or retry.
    Unavailable(String),
}

/// Reads `vault.json` (creating a vault on first run) and, with the lock off, opens the key. Called once
/// before anything reads a secret; may wait for the OS keyring.
pub fn start() -> Start {
    let Some(path) = file_path() else {
        return Start::Unavailable("no config directory".into());
    };
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return create(),
        Err(e) => return Start::Unavailable(format!("vault.json unreadable: {e}")),
    };
    // A BOM from an editor that touched the file is not damage.
    let file: VaultFile = match serde_json::from_str(text.trim_start_matches('\u{feff}')) {
        Ok(f) => f,
        Err(e) => return Start::Unavailable(format!("vault.json is damaged: {e}")),
    };
    STATE.write().unwrap().file = Some(file.clone());
    if file.method != Method::Off {
        return Start::Locked;
    }
    match load_os(file.store) {
        Ok(Some(key)) => {
            STATE.write().unwrap().dek = Some(key.clone());
            #[cfg(target_os = "linux")]
            upgrade_file_store(&file, &key);
            Start::Open
        }
        Ok(None) => Start::Unavailable("the vault's key is missing".into()),
        Err(e) => Start::Unavailable(e),
    }
}

/// A first run: a new key, kept by the OS.
fn create() -> Start {
    let made = (|| {
        let key = Key::random()?;
        let store = store_os(&key)?;
        write_file(&VaultFile {
            version: 1,
            store,
            ..Default::default()
        })?;
        STATE.write().unwrap().dek = Some(key);
        log::info!("vault: created (key kept in {store:?})");
        Ok::<(), String>(())
    })();
    match made {
        Ok(()) => Start::Open,
        Err(e) => Start::Unavailable(e),
    }
}

/// A file-kept key (no Secret Service at the time) moves into the Secret Service once there is one.
#[cfg(target_os = "linux")]
fn upgrade_file_store(file: &VaultFile, key: &Key) {
    if file.store != Store::File || linux::store_key(key.bytes()).is_err() {
        return;
    }
    let mut next = file.clone();
    next.store = Store::SecretService;
    if write_file(&next).is_ok() {
        log::info!("vault: the key moved from a file into the Secret Service");
        if let Some(path) = key_path() {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// The key is in memory (the vault was opened or unlocked).
pub fn is_open() -> bool {
    STATE.read().unwrap().dek.is_some()
}

/// Whether `text` is sealed by the vault (else it's pre-vault).
pub fn is_sealed(text: &str) -> bool {
    text.trim_start().starts_with(PREFIX)
}

/// Encrypts `plain` for `purpose`; `None` while the vault is locked.
pub fn seal(purpose: &str, plain: &[u8]) -> Option<String> {
    let key = current_key()?;
    seal_with(&key, purpose, plain)
        .map_err(|e| log::warn!("vault: {e}"))
        .ok()
}

pub fn seal_str(purpose: &str, plain: &str) -> Option<String> {
    seal(purpose, plain.as_bytes())
}

/// Decrypts a value [`seal`] made for `purpose`; `None` while locked or when it doesn't open.
pub fn open(purpose: &str, sealed: &str) -> Option<Zeroizing<Vec<u8>>> {
    open_with(&current_key()?, purpose, sealed)
}

pub fn open_str(purpose: &str, sealed: &str) -> Option<String> {
    String::from_utf8(open(purpose, sealed)?.to_vec()).ok()
}

pub fn method() -> Method {
    current_file().method
}

pub fn store() -> Store {
    current_file().store
}

pub fn auto_lock_minutes() -> u32 {
    current_file().auto_lock_minutes
}

pub fn set_auto_lock_minutes(minutes: u32) {
    let mut file = current_file();
    file.auto_lock_minutes = minutes;
    if let Err(e) = write_file(&file) {
        log::warn!("vault: {e}");
    }
}

pub fn lock_on_hide() -> bool {
    current_file().lock_on_hide
}

pub fn set_lock_on_hide(on: bool) {
    let mut file = current_file();
    file.lock_on_hide = on;
    if let Err(e) = write_file(&file) {
        log::warn!("vault: {e}");
    }
}

/// Why unlocking (or turning the lock on or off) failed.
#[derive(Clone, Debug, PartialEq)]
pub enum LockError {
    /// The user closed the system prompt.
    Cancelled,
    WrongPassword,
    /// Windows Hello (or Touch ID) isn't set up, or its key is gone.
    Unavailable(String),
    Failed(String),
}

/// Whether the OS can verify the user (Windows Hello, Touch ID or Mac password). Blocks: call off the UI thread.
pub fn os_lock_available() -> bool {
    #[cfg(windows)]
    return win::available();
    #[cfg(target_os = "macos")]
    return mac::owner_auth_available();
    #[cfg(not(any(windows, target_os = "macos")))]
    false
}

/// Keeps `key` as the open key; an already open key must be the same one (a re-lock).
fn install(key: Key) -> Result<(), LockError> {
    let mut state = STATE.write().unwrap();
    match &state.dek {
        Some(open) if *open != key => Err(LockError::Failed(
            "the vault opened with a different key".into(),
        )),
        _ => {
            state.dek = Some(key);
            Ok(())
        }
    }
}

/// Opens the vault with the app password (Argon2id: call it off the UI thread).
pub fn unlock_with_password(password: &str) -> Result<(), LockError> {
    let wrap = current_file()
        .password
        .ok_or_else(|| LockError::Unavailable("no app password is set".into()))?;
    let salt =
        from_hex(&wrap.salt).ok_or_else(|| LockError::Failed("vault.json is damaged".into()))?;
    let kek = password_kek(password, &salt, wrap.cost).map_err(LockError::Failed)?;
    install(unwrap(&kek, purpose::WRAP_PASSWORD, &wrap.key).ok_or(LockError::WrongPassword)?)
}

/// Opens the vault after the OS verifies the user; blocks on the system prompt, so call it off the UI thread.
/// `reason` is shown in the macOS prompt.
pub fn unlock_with_os(reason: &str) -> Result<(), LockError> {
    #[cfg(windows)]
    {
        let _ = reason;
        let wrap = current_file().hello.ok_or_else(|| {
            LockError::Unavailable("Windows Hello isn't set up for KCIKTV".into())
        })?;
        let (challenge, salt) = match (from_hex(&wrap.challenge), from_hex(&wrap.salt)) {
            (Some(c), Some(s)) => (c, s),
            _ => return Err(LockError::Failed("vault.json is damaged".into())),
        };
        let signature = Zeroizing::new(win::sign(&challenge, false)?);
        let kek = hello_kek(&signature, &salt);
        let key = unwrap(&kek, purpose::WRAP_HELLO, &wrap.key).ok_or_else(|| {
            LockError::Failed(
                "Windows Hello gave a different signature (was its key replaced?)".into(),
            )
        })?;
        install(key)
    }
    #[cfg(target_os = "macos")]
    {
        mac::verify_owner(reason)?;
        let key = load_os(Store::Keychain)
            .map_err(LockError::Failed)?
            .ok_or_else(|| LockError::Failed("the key is missing from the Keychain".into()))?;
        install(key)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = reason;
        Err(LockError::Unavailable(
            "this system has no user verification for apps; use an app password".into(),
        ))
    }
}

/// Turns the lock on with an app password: wraps the DEK with it and removes the OS copy. Argon2id: call it
/// off the UI thread.
pub fn enable_password(password: &str) -> Result<(), LockError> {
    let dek = current_key().ok_or_else(|| LockError::Failed("the vault is locked".into()))?;
    let salt: [u8; 16] = random_bytes().map_err(LockError::Failed)?;
    let kek = password_kek(password, &salt, PASSWORD_COST).map_err(LockError::Failed)?;
    let mut file = current_file();
    let old_store = file.store;
    file.password = Some(PasswordWrap {
        salt: to_hex(&salt),
        cost: PASSWORD_COST,
        key: wrap(&kek, purpose::WRAP_PASSWORD, &dek).map_err(LockError::Failed)?,
    });
    file.method = Method::Password;
    file.store = Store::None;
    // The wrap is saved before the OS copy goes, so a crash in between can't lose the key.
    write_file(&file).map_err(LockError::Failed)?;
    delete_os(old_store);
    log::info!("vault: app lock on (password)");
    Ok(())
}

/// Turns the lock on with Windows Hello (creating KCIKTV's Hello key) or Touch ID / the Mac password. Blocks
/// on the system prompt: call it off the UI thread.
pub fn enable_os(reason: &str) -> Result<(), LockError> {
    let dek = current_key().ok_or_else(|| LockError::Failed("the vault is locked".into()))?;
    #[cfg(windows)]
    {
        let _ = reason;
        let challenge: [u8; 32] = random_bytes().map_err(LockError::Failed)?;
        let salt: [u8; 32] = random_bytes().map_err(LockError::Failed)?;
        let signature = Zeroizing::new(win::sign(&challenge, true)?);
        let kek = hello_kek(&signature, &salt);
        let mut file = current_file();
        let old_store = file.store;
        file.hello = Some(HelloWrap {
            challenge: to_hex(&challenge),
            salt: to_hex(&salt),
            key: wrap(&kek, purpose::WRAP_HELLO, &dek).map_err(LockError::Failed)?,
        });
        file.method = Method::Os;
        file.store = Store::None;
        write_file(&file).map_err(LockError::Failed)?;
        delete_os(old_store);
        log::info!("vault: app lock on (Windows Hello)");
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        mac::verify_owner(reason)?;
        // The Keychain keeps the key; the lock verifies the owner before reading it.
        let mut file = current_file();
        if file.store != Store::Keychain {
            file.store = store_os(&dek).map_err(LockError::Failed)?;
        }
        file.method = Method::Os;
        write_file(&file).map_err(LockError::Failed)?;
        log::info!("vault: app lock on (Touch ID / Mac password)");
        Ok(())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (reason, dek);
        Err(LockError::Unavailable(
            "this system has no user verification for apps; use an app password".into(),
        ))
    }
}

/// Turns the lock off right after [`unlock_with_password`] or [`unlock_with_os`] succeeded: the OS keeps the
/// key again and the lock's wraps go.
pub fn disable() -> Result<(), LockError> {
    let dek = current_key().ok_or_else(|| LockError::Failed("the vault is locked".into()))?;
    let mut file = current_file();
    let had_hello = file.hello.is_some();
    file.store = store_os(&dek).map_err(LockError::Failed)?;
    file.method = Method::Off;
    file.hello = None;
    file.password = None;
    write_file(&file).map_err(LockError::Failed)?;
    if had_hello {
        forget_hello();
    }
    log::info!("vault: app lock off (key kept in {:?})", file.store);
    Ok(())
}

/// Starts over with a new OS-kept key and the lock off; everything sealed with the old key is lost (the caller
/// forgets those files). Keeps the auto-lock choices.
pub fn reset() -> Result<(), String> {
    let old = current_file();
    delete_os(old.store);
    if old.hello.is_some() {
        forget_hello();
    }
    let key = Key::random()?;
    let store = store_os(&key)?;
    write_file(&VaultFile {
        version: 1,
        store,
        auto_lock_minutes: old.auto_lock_minutes,
        lock_on_hide: old.lock_on_hide,
        ..Default::default()
    })?;
    STATE.write().unwrap().dek = Some(key);
    log::info!("vault: reset (key kept in {store:?})");
    Ok(())
}

/// Removes KCIKTV's Windows Hello key (no prompt), in the background.
fn forget_hello() {
    #[cfg(windows)]
    std::thread::spawn(win::delete);
}

/// A fixed in-memory key, for tests of what seals with the vault.
#[cfg(test)]
pub fn open_for_tests() {
    let mut state = STATE.write().unwrap();
    if state.dek.is_none() {
        state.dek = Key::from_slice(&[7u8; KEY_LEN]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_COST: Cost = Cost {
        m_kib: 64,
        t: 1,
        p: 1,
    };

    #[test]
    fn seal_round_trip() {
        let key = Key::random().unwrap();
        let sealed = seal_with(&key, purpose::SESSION, b"Bearer abc").unwrap();
        assert!(is_sealed(&sealed));
        assert!(!sealed.contains("abc"));
        assert_eq!(
            open_with(&key, purpose::SESSION, &sealed)
                .unwrap()
                .as_slice(),
            b"Bearer abc"
        );
        // A fresh nonce every time.
        assert_ne!(
            sealed,
            seal_with(&key, purpose::SESSION, b"Bearer abc").unwrap()
        );
    }

    #[test]
    fn wrong_key_purpose_or_damage_fails() {
        let key = Key::random().unwrap();
        let other = Key::random().unwrap();
        let sealed = seal_with(&key, &purpose::account(5), b"t").unwrap();
        assert!(open_with(&other, &purpose::account(5), &sealed).is_none());
        assert!(open_with(&key, &purpose::account(6), &sealed).is_none());
        assert!(open_with(&key, purpose::SESSION, &sealed).is_none());
        let mut damaged = sealed.clone();
        let last = damaged.pop().unwrap();
        damaged.push(if last == '0' { '1' } else { '0' });
        assert!(open_with(&key, &purpose::account(5), &damaged).is_none());
        assert!(open_with(&key, &purpose::account(5), "kv1:00").is_none());
        assert!(open_with(&key, &purpose::account(5), "deadbeef").is_none());
    }

    #[test]
    fn password_wrap() {
        let dek = Key::random().unwrap();
        let salt = [3u8; 16];
        let kek = password_kek("correct horse", &salt, TEST_COST).unwrap();
        let wrapped = wrap(&kek, purpose::WRAP_PASSWORD, &dek).unwrap();
        let again = password_kek("correct horse", &salt, TEST_COST).unwrap();
        assert!(unwrap(&again, purpose::WRAP_PASSWORD, &wrapped).unwrap() == dek);
        let wrong = password_kek("correct horsf", &salt, TEST_COST).unwrap();
        assert!(unwrap(&wrong, purpose::WRAP_PASSWORD, &wrapped).is_none());
        // The same password with another salt is another key.
        let salted = password_kek("correct horse", &[4u8; 16], TEST_COST).unwrap();
        assert!(unwrap(&salted, purpose::WRAP_PASSWORD, &wrapped).is_none());
        // A wrap for one lock doesn't open as another's.
        assert!(unwrap(&again, purpose::WRAP_HELLO, &wrapped).is_none());
    }

    #[test]
    fn hello_kek_is_stable_per_signature() {
        let dek = Key::random().unwrap();
        let wrapped = wrap(&hello_kek(b"signature", b"salt"), purpose::WRAP_HELLO, &dek).unwrap();
        assert!(
            unwrap(
                &hello_kek(b"signature", b"salt"),
                purpose::WRAP_HELLO,
                &wrapped
            )
            .unwrap()
                == dek
        );
        assert!(
            unwrap(
                &hello_kek(b"signaturf", b"salt"),
                purpose::WRAP_HELLO,
                &wrapped
            )
            .is_none()
        );
        assert!(
            unwrap(
                &hello_kek(b"signature", b"pepper"),
                purpose::WRAP_HELLO,
                &wrapped
            )
            .is_none()
        );
    }

    #[test]
    fn vault_file_round_trip() {
        let file = VaultFile {
            version: 1,
            store: Store::SecretService,
            method: Method::Password,
            password: Some(PasswordWrap {
                salt: "00".into(),
                cost: PASSWORD_COST,
                key: "kv1:00".into(),
            }),
            auto_lock_minutes: 15,
            ..Default::default()
        };
        let json = serde_json::to_string(&file).unwrap();
        assert!(json.contains("\"secret-service\"") && json.contains("\"password\""));
        let back: VaultFile = serde_json::from_str(&json).unwrap();
        assert_eq!(
            (back.store, back.method, back.auto_lock_minutes),
            (Store::SecretService, Method::Password, 15)
        );
        // Missing fields fall back to the defaults (lock off).
        let empty: VaultFile = serde_json::from_str("{}").unwrap();
        assert_eq!((empty.store, empty.method), (Store::None, Method::Off));
    }

    #[test]
    fn keys_compare_and_parse() {
        let a = Key::from_slice(&[1u8; KEY_LEN]).unwrap();
        assert!(a == Key::from_slice(&[1u8; KEY_LEN]).unwrap());
        assert!(a != Key::from_slice(&[2u8; KEY_LEN]).unwrap());
        assert!(Key::from_slice(&[1u8; 31]).is_none());
        assert!(Key::from_slice(&[1u8; 33]).is_none());
    }
}

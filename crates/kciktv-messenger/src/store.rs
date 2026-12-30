//! The messenger's state on disk: one file sealed with XChaCha20-Poly1305 under a 32-byte key from the app's
//! secret store. Written whole, at most every few seconds, through a temporary file and a rename, so a crash
//! leaves the old state or the new one, never half of one.

use chacha20poly1305::aead::{Aead, AeadCore, KeyInit, OsRng, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};

const FILE: &str = "messenger.bin";
const MAGIC: &[u8; 5] = b"kcm1:";
const AAD: &[u8] = b"kciktv/messenger-state";
/// Wraps already handled (by id), so a relay sending them again changes nothing.
pub const SEEN_CAP: usize = 4000;
/// Messages kept per conversation.
pub const HISTORY_CAP: usize = 2000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MsgStatus {
    /// Sealed, no relay has taken it yet.
    Pending,
    /// At least one relay stored it.
    Sent,
    /// No relay took it.
    Failed,
    /// From the peer (not read here yet).
    Received,
    /// Mine: on one of their devices. Theirs: (unused).
    Delivered,
    /// Mine: they opened it. Theirs: read here.
    Read,
}

impl MsgStatus {
    /// How far a message of mine got (never goes back).
    pub fn rank(self) -> u8 {
        match self {
            MsgStatus::Pending | MsgStatus::Failed => 0,
            MsgStatus::Sent => 1,
            MsgStatus::Delivered => 2,
            MsgStatus::Read => 3,
            MsgStatus::Received => 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredMessage {
    pub id: String,
    pub mine: bool,
    pub text: String,
    pub at: u64,
    pub status: MsgStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Contact {
    pub kick_id: i64,
    pub kick_name: String,
    /// The device keys of their directory (hex) and when it was signed.
    pub devices: Vec<String>,
    pub directory_at: u64,
    /// Proved through their Kick chat (or the safety code compared).
    #[serde(default)]
    pub verified: bool,
    /// A different identity showed up for their Kick account after this one was trusted.
    #[serde(default)]
    pub key_changed: bool,
    /// Their Kick bio carries the code of this identity ([`crate::proto::bio_code`]): the account is theirs.
    #[serde(default)]
    pub kick_verified: bool,
    /// When that was (UNIX seconds).
    #[serde(default)]
    pub kick_verified_at: u64,
    /// When they were last on screen, as their presence said (UNIX seconds).
    #[serde(default)]
    pub last_seen: u64,
    /// Their devices' ML-KEM keys (device → base64), from their directory.
    #[serde(default)]
    pub kems: HashMap<String, String>,
    /// The user took their messages in (a request accepted, or the user wrote to them first).
    #[serde(default)]
    pub accepted: bool,
    /// Where to wake each of their devices (UnifiedPush endpoints; device → https URL), as they told me.
    #[serde(default)]
    pub push: HashMap<String, String>,
    /// Their directory says strangers need their message key.
    #[serde(default)]
    pub key_required: bool,
    /// Their message key, as the user typed it (sent inside my messages to them).
    #[serde(default)]
    pub their_key: Option<String>,
    /// Wrong keys they sent me (three: they are ignored).
    #[serde(default)]
    pub key_strikes: u8,
    /// They turned my key down (wrong or missing): tries left, until a new key is typed.
    #[serde(default)]
    pub key_rejected: Option<u8>,
}

/// Who may write to me straight in; the rest become requests (or, with `Nobody`, are dropped).
/// People let in (a request accepted, written to, the safety code compared) always may.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WritePolicy {
    /// Anyone (no requests).
    Everyone,
    /// Those whose Kick bio proves the account is theirs; others are requests.
    KickVerified,
    /// Only people I let in; everyone else is a request.
    #[default]
    Contacts,
    /// Only people I let in; nobody new reaches me (no requests either).
    Nobody,
}

impl WritePolicy {
    pub fn as_str(self) -> &'static str {
        match self {
            WritePolicy::Everyone => "everyone",
            WritePolicy::KickVerified => "kick",
            WritePolicy::Contacts => "contacts",
            WritePolicy::Nobody => "nobody",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "everyone" => WritePolicy::Everyone,
            "kick" => WritePolicy::KickVerified,
            "contacts" => WritePolicy::Contacts,
            "nobody" => WritePolicy::Nobody,
            _ => return None,
        })
    }
}

/// How one conversation is handled on this device (not sent anywhere).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatPrefs {
    /// No notifications until then (UNIX seconds; `u64::MAX`: until turned back on; 0: not muted).
    #[serde(default)]
    pub muted_until: u64,
    /// Kept at the top of the list (when it was pinned, UNIX seconds; 0: not pinned).
    #[serde(default)]
    pub pinned_at: u64,
    /// Its notifications make no sound.
    #[serde(default)]
    pub no_sound: bool,
    /// Its notifications don't vibrate.
    #[serde(default)]
    pub no_vibrate: bool,
    /// Marked unread by the user (cleared when it is read).
    #[serde(default)]
    pub marked_unread: bool,
    /// Blocked: their messages are dropped, they get no receipts, presence or wake-ups.
    #[serde(default)]
    pub blocked: bool,
}

impl ChatPrefs {
    pub fn is_default(&self) -> bool {
        *self == ChatPrefs::default()
    }
    /// Muted at `now` (UNIX seconds).
    pub fn muted(&self, now: u64) -> bool {
        self.muted_until > now
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct State {
    pub identity_sk: String,
    pub device_sk: String,
    pub device_name: String,
    pub kick_id: i64,
    pub kick_name: String,
    /// This user's directory as last published: devices (hex keys, names, dates).
    pub devices: Vec<crate::proto::Device>,
    pub directory_published: u64,
    /// Peers by identity key (hex).
    pub contacts: HashMap<String, Contact>,
    /// Kick account → the identity first trusted for it (trust on first use).
    pub kick_pins: HashMap<i64, String>,
    pub conversations: HashMap<String, Vec<StoredMessage>>,
    pub unread: HashMap<String, u32>,
    pub seen: VecDeque<String>,
    /// The newest wrap time seen: the next connect asks from there (less two days).
    pub inbox_since: u64,
    pub relays: Vec<String>,
    /// Presence off: none sent (and others' not shown).
    #[serde(default)]
    pub hide_presence: bool,
    /// Read receipts off: none sent (and others' not shown).
    #[serde(default)]
    pub hide_read_receipts: bool,
    /// When the own directory `devices` came from was signed (UNIX seconds): a newer one (from
    /// another device holding the identity) is taken over.
    #[serde(default)]
    pub devices_at: u64,
    /// This device's ML-KEM keys, newest last (rotated weekly; old ones forgotten).
    #[serde(default)]
    pub kem_keys: Vec<crate::proto::KemSecret>,
    /// Messages from people not proven yet, held until they are (or the user lets them in).
    #[serde(default)]
    pub requests: HashMap<String, Vec<StoredMessage>>,
    /// Anyone may write (no requests): off by default. Kept for older states; [`State::write_policy`] wins.
    #[serde(default)]
    pub allow_unverified: bool,
    /// Who may write straight in (none: from `allow_unverified`).
    #[serde(default)]
    pub write_policy: Option<WritePolicy>,
    /// This device's UnifiedPush endpoint (others POST to it to wake this device).
    #[serde(default)]
    pub push_url: Option<String>,
    /// Who was told it, and when (peer → UNIX seconds).
    #[serde(default)]
    pub push_told: HashMap<String, u64>,
    /// Per-conversation settings here (peer → prefs; only the non-default ones).
    #[serde(default)]
    pub chat_prefs: HashMap<String, ChatPrefs>,
    /// My message key (4 digits): strangers who don't send it can't reach me. None: not asked.
    #[serde(default)]
    pub write_key: Option<String>,
    /// When the policy or the key last changed (here or on my other device; UNIX seconds).
    #[serde(default)]
    pub privacy_at: u64,
    /// Linked to another device's identity (scanned there): its public key (hex), and no
    /// `identity_sk` here. That device signs the directory; this one only reads it.
    #[serde(default)]
    pub identity_pk: String,
    /// When this device was linked (UNIX seconds): a directory newer than this without it means
    /// it was taken off.
    #[serde(default)]
    pub linked_at: u64,
    /// The link code shown, waiting for its grants (the history may come in several).
    #[serde(default)]
    pub link: Option<PendingLink>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PendingLink {
    /// 16 random bytes (hex) in the code: a grant carrying it came from whoever scanned it.
    pub secret: String,
    /// When the code was made (UNIX seconds): a new one after half an hour.
    pub at: u64,
    /// Grant parts taken, of `parts`.
    pub done: Vec<u32>,
    pub parts: u32,
}

impl State {
    /// A Kick bio proof alone doesn't let a contact write straight in: a stranger proven on Kick is
    /// still a request (with the proof shown on it).
    pub fn may_write(&self, peer: &str) -> bool {
        if self.is_blocked(peer) {
            return false;
        }
        let Some(c) = self.contacts.get(peer) else { return self.policy() == WritePolicy::Everyone };
        if self.knows(peer) {
            return true;
        }
        match self.policy() {
            WritePolicy::Everyone => true,
            WritePolicy::KickVerified => c.kick_verified,
            WritePolicy::Contacts | WritePolicy::Nobody => false,
        }
    }

    /// Someone I let in: a request accepted, written to, or the safety code compared.
    pub fn knows(&self, peer: &str) -> bool {
        let Some(c) = self.contacts.get(peer) else { return false };
        c.verified || c.accepted || self.conversations.get(peer).map(|l| l.iter().any(|m| m.mine)).unwrap_or(false)
    }

    /// Strangers come as requests (`Contacts`) or not at all (`Nobody`); the older `Everyone` and
    /// `KickVerified` settings count as `Contacts`.
    pub fn policy(&self) -> WritePolicy {
        match self.write_policy {
            Some(WritePolicy::Nobody) => WritePolicy::Nobody,
            _ => WritePolicy::Contacts,
        }
    }
}

impl State {
    pub fn is_blocked(&self, peer: &str) -> bool {
        self.chat_prefs.get(peer).map(|p| p.blocked).unwrap_or(false)
    }

    pub fn mark_seen(&mut self, id: &str) -> bool {
        if self.seen.iter().any(|s| s == id) {
            return false;
        }
        self.seen.push_back(id.to_string());
        while self.seen.len() > SEEN_CAP {
            self.seen.pop_front();
        }
        true
    }

    /// Adds a message to a conversation (once; by id), oldest first.
    pub fn push_message(&mut self, peer: &str, msg: StoredMessage) -> bool {
        let list = self.conversations.entry(peer.to_string()).or_default();
        if list.iter().any(|m| m.id == msg.id) {
            return false;
        }
        let at = msg.at;
        let pos = list.iter().rposition(|m| m.at <= at).map(|p| p + 1).unwrap_or(0);
        list.insert(pos, msg);
        if list.len() > HISTORY_CAP {
            let extra = list.len() - HISTORY_CAP;
            list.drain(0..extra);
        }
        true
    }
}

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("the state can't be opened with this key")]
    Key,
    #[error("corrupt state")]
    Corrupt,
}

pub struct Store {
    path: PathBuf,
    cipher: XChaCha20Poly1305,
}

impl Store {
    pub fn new(dir: &Path, key: &[u8; 32]) -> Self {
        Store { path: dir.join(FILE), cipher: XChaCha20Poly1305::new(key.into()) }
    }

    /// The saved state; none when there is no file yet.
    pub fn load(&self) -> Result<Option<State>, StoreError> {
        let bytes = match std::fs::read(&self.path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        if bytes.len() < MAGIC.len() + 24 || &bytes[..MAGIC.len()] != MAGIC {
            return Err(StoreError::Corrupt);
        }
        let nonce = XNonce::from_slice(&bytes[MAGIC.len()..MAGIC.len() + 24]);
        let plain = self
            .cipher
            .decrypt(nonce, Payload { msg: &bytes[MAGIC.len() + 24..], aad: AAD })
            .map_err(|_| StoreError::Key)?;
        serde_json::from_slice(&plain).map(Some).map_err(|_| StoreError::Corrupt)
    }

    pub fn save(&self, state: &State) -> Result<(), StoreError> {
        let plain = serde_json::to_vec(state).map_err(|_| StoreError::Corrupt)?;
        let nonce = XChaCha20Poly1305::generate_nonce(&mut OsRng);
        let sealed = self.cipher.encrypt(&nonce, Payload { msg: &plain, aad: AAD }).map_err(|_| StoreError::Key)?;
        let mut out = Vec::with_capacity(MAGIC.len() + 24 + sealed.len());
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&sealed);
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = self.path.with_extension("tmp");
        std::fs::write(&tmp, &out)?;
        std::fs::rename(&tmp, &self.path)?;
        Ok(())
    }

    /// Forgets everything (signing out of the messenger).
    pub fn wipe(&self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sealed_roundtrip() {
        let dir = std::env::temp_dir().join(format!("kcm-test-{}", std::process::id()));
        let store = Store::new(&dir, &[7u8; 32]);
        let mut st = State { kick_name: "ali".into(), ..Default::default() };
        st.push_message("p", StoredMessage { id: "1".into(), mine: true, text: "x".into(), at: 5, status: MsgStatus::Sent, reply_to: None });
        store.save(&st).unwrap();
        let back = store.load().unwrap().unwrap();
        assert_eq!(back.kick_name, "ali");
        assert_eq!(back.conversations["p"].len(), 1);
        // The plain text is not in the file.
        assert!(!std::fs::read(dir.join(FILE)).unwrap().windows(3).any(|w| w == b"ali"));
        assert!(matches!(Store::new(&dir, &[8u8; 32]).load(), Err(StoreError::Key)));
        store.wipe();
        let _ = std::fs::remove_dir(&dir);
    }
}

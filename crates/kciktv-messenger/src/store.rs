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
/// Ids of messages deleted here, kept so a relay sending them again doesn't bring them back.
pub const DELETED_CAP: usize = 5000;
/// Strangers' directories held in memory (never written) until they are let in.
pub const STRANGERS_CAP: usize = 64;
/// How long a Kick bio proof lets messages straight in (seconds). The code has to stay in the bio:
/// past this, what comes is held until the bio is read again.
pub const PROOF_FRESH: u64 = 24 * 3600;
/// (device, control type) → newest control time, at most this many.
const CONTROL_AT_CAP: usize = 2000;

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
    /// The relays their directory names (their wraps are left there too).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relays: Vec<String>,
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
    /// When this user's own Kick bio last carried their code (UNIX seconds; 0: not proven). Unproven,
    /// nothing is sent or let in: the account could be anyone's.
    #[serde(default)]
    pub own_proven_at: u64,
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
    /// The newest control of each kind from each device ("device:kind" → rumor time): an older one
    /// a relay replays is dropped.
    #[serde(default)]
    pub control_at: HashMap<String, u64>,
    /// Message ids deleted here (oldest first, at most [`DELETED_CAP`]).
    #[serde(default)]
    pub deleted: VecDeque<String>,
    /// People who wrote without being contacts: in memory only, at most [`STRANGERS_CAP`].
    #[serde(skip)]
    pub strangers: Strangers,
}

/// Strangers' profiles, the least recently used dropped first.
#[derive(Debug, Clone, Default)]
pub struct Strangers {
    map: HashMap<String, Contact>,
    order: VecDeque<String>,
}

impl Strangers {
    pub fn get(&self, peer: &str) -> Option<&Contact> {
        self.map.get(peer)
    }

    pub fn get_mut(&mut self, peer: &str) -> Option<&mut Contact> {
        self.touch(peer);
        self.map.get_mut(peer)
    }

    /// Their entry, made when missing (the oldest goes past the cap).
    pub fn entry(&mut self, peer: &str) -> &mut Contact {
        if !self.map.contains_key(peer) {
            while self.map.len() >= STRANGERS_CAP {
                let Some(old) = self.order.pop_front() else { break };
                self.map.remove(&old);
            }
            self.map.insert(peer.to_string(), Contact::default());
        }
        self.touch(peer);
        self.map.get_mut(peer).expect("just inserted")
    }

    pub fn remove(&mut self, peer: &str) -> Option<Contact> {
        self.order.retain(|p| p != peer);
        self.map.remove(peer)
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    fn touch(&mut self, peer: &str) {
        if self.map.contains_key(peer) {
            self.order.retain(|p| p != peer);
            self.order.push_back(peer.to_string());
        }
    }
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
    /// Only proven accounts talk: mine and theirs both carry the code in the Kick bio (theirs read
    /// within [`PROOF_FRESH`]). A Kick bio proof alone doesn't let a stranger write straight in: they
    /// are still a request (with the proof shown on it).
    pub fn may_write(&self, peer: &str) -> bool {
        if self.is_blocked(peer) || !self.own_proven() {
            return false;
        }
        let Some(c) = self.contacts.get(peer) else { return false };
        if !proof_fresh(c, now_secs()) {
            return false;
        }
        if self.knows(peer) {
            return true;
        }
        match self.policy() {
            WritePolicy::Everyone | WritePolicy::KickVerified => true,
            WritePolicy::Contacts | WritePolicy::Nobody => false,
        }
    }

    /// This user's own Kick bio carries their code.
    pub fn own_proven(&self) -> bool {
        self.own_proven_at > 0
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

/// Their Kick bio carried their code within [`PROOF_FRESH`].
pub fn proof_fresh(c: &Contact, now: u64) -> bool {
    c.kick_verified && now.saturating_sub(c.kick_verified_at) < PROOF_FRESH
}

pub fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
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

    /// A contact, or a stranger held in memory.
    pub fn contact_or_stranger(&self, peer: &str) -> Option<&Contact> {
        self.contacts.get(peer).or_else(|| self.strangers.get(peer))
    }

    pub fn contact_or_stranger_mut(&mut self, peer: &str) -> Option<&mut Contact> {
        match self.contacts.get_mut(peer) {
            Some(c) => Some(c),
            None => self.strangers.get_mut(peer),
        }
    }

    /// A stranger the user let in (wrote to, accepted, verified) becomes a kept contact. Whether
    /// they are one now.
    pub fn keep_stranger(&mut self, peer: &str) -> bool {
        if self.contacts.contains_key(peer) {
            return true;
        }
        match self.strangers.remove(peer) {
            Some(c) => {
                self.contacts.insert(peer.to_string(), c);
                true
            }
            None => false,
        }
    }

    /// Whether a control of `kind` from `device` sent at `at` is not older than the newest taken
    /// (it becomes the newest when so).
    pub fn fresh_control(&mut self, device: &str, kind: &str, at: u64) -> bool {
        let key = format!("{device}:{kind}");
        match self.control_at.get(&key) {
            Some(last) if at < *last => return false,
            Some(last) if at == *last => return true,
            _ => {}
        }
        if !self.control_at.contains_key(&key) && self.control_at.len() >= CONTROL_AT_CAP {
            let oldest = self.control_at.iter().min_by_key(|(_, t)| **t).map(|(k, _)| k.clone());
            if let Some(oldest) = oldest {
                self.control_at.remove(&oldest);
            }
        }
        self.control_at.insert(key, at);
        true
    }

    /// Remembers deleted message ids (so they don't come back).
    pub fn tombstone<'a>(&mut self, ids: impl IntoIterator<Item = &'a str>) {
        for id in ids {
            if !self.deleted.iter().any(|d| d == id) {
                self.deleted.push_back(id.to_string());
            }
        }
        while self.deleted.len() > DELETED_CAP {
            self.deleted.pop_front();
        }
    }

    pub fn is_deleted(&self, id: &str) -> bool {
        self.deleted.iter().any(|d| d == id)
    }

    /// Adds a message to a conversation (once; by id, never one deleted here), oldest first.
    pub fn push_message(&mut self, peer: &str, msg: StoredMessage) -> bool {
        if self.is_deleted(&msg.id) {
            return false;
        }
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

    #[test]
    fn strangers_capped_and_not_written() {
        let mut st = State::default();
        for i in 0..STRANGERS_CAP + 10 {
            st.strangers.entry(&format!("p{i}")).kick_id = i as i64;
        }
        assert_eq!(st.strangers.len(), STRANGERS_CAP);
        assert!(st.strangers.get("p0").is_none(), "the oldest went first");
        assert!(serde_json::to_string(&st).unwrap().find("p70").is_none());
        assert!(st.keep_stranger("p70"));
        assert!(st.contacts.contains_key("p70") && st.strangers.get("p70").is_none());
    }

    #[test]
    fn older_controls_dropped() {
        let mut st = State::default();
        assert!(st.fresh_control("d", "push", 100));
        assert!(st.fresh_control("d", "push", 100));
        assert!(!st.fresh_control("d", "push", 99));
        assert!(st.fresh_control("d", "device_kem", 50));
        assert!(st.fresh_control("d", "push", 101));
        st.tombstone(["m1"]);
        assert!(!st.push_message("p", StoredMessage { id: "m1".into(), mine: false, text: "x".into(), at: 1, status: MsgStatus::Received, reply_to: None }));
    }
}

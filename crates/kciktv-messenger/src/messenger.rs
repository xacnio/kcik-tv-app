//! The running messenger: the keys and conversations (store), the relays (pool), and what
//! happens between them. The apps hold one [`Messenger`] and hear from it through a
//! [`MessengerListener`] (on the runtime's threads; a UI moves to its own thread).

use crate::proto::{self, Device, Directory, Profile};
use crate::relay::{DEFAULT_RELAYS, FIRST_RELAYS, Pool, RelayEvent};
use crate::store::{Contact, MsgStatus, State, Store};
pub use crate::store::{ChatPrefs, WritePolicy};
use nostr::prelude::*;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::runtime::Handle;
use tokio::sync::oneshot;

pub use crate::store::MsgStatus as MessageStatus;
pub use crate::store::StoredMessage as Message;

const SUB_INBOX: &str = "inbox";
const SUB_DIRS: &str = "dirs";
const SUB_PRESENCE: &str = "presence";
// Presence is pulled, never broadcast: a device asks only for its open chat (every [`ASK_EVERY`]) and the
// asked device reports changes for [`WATCH_FOR`], so a long chat list costs nothing.
const ASK_EVERY: u64 = 240;
const WATCH_FOR: u64 = 330;
/// One answer per peer this often at most (relays hand the same ask over several times).
const ANSWER_GAP: u64 = 20;
/// Requests kept at most (people), and messages in one.
const MAX_REQUESTS: usize = 50;
/// New requests taken in an hour at most (a flood of strangers is dropped past this).
const NEW_REQUESTS_PER_HOUR: usize = 20;
/// Wrong message keys from one sender before they are ignored.
const KEY_STRIKES: u8 = 3;
const REQUEST_MESSAGES: usize = 20;
/// Ids in one receipt at most (the newest).
const RECEIPT_IDS: usize = 60;
/// A contact is told the push endpoint again after this long (a new device of theirs learns it).
const PUSH_RETELL: u64 = 7 * 24 * 3600;
/// One wake per endpoint this often at most (the woken device stays on the relays a while).
const WAKE_GAP: u64 = 20;
/// A directory is signed again after this long (relays may drop old events).
const REPUBLISH_AFTER: u64 = 3 * 24 * 3600;

#[derive(Debug, thiserror::Error)]
pub enum MessengerError {
    #[error("store: {0}")]
    Store(#[from] crate::store::StoreError),
    #[error("{0}")]
    Proto(#[from] proto::ProtoError),
    #[error("unknown contact")]
    UnknownContact,
    #[error("no Kick account linked yet")]
    NoKickAccount,
    #[error("invalid key")]
    InvalidKey,
    #[error("not a KCIKTV link code")]
    InvalidLink,
    #[error("too many devices")]
    TooManyDevices,
    #[error("not connected to any relay")]
    Offline,
    #[error("wrong password")]
    WrongPassword,
    #[error("not an exported key")]
    NotAKey,
    #[error("the key belongs to another Kick account")]
    OtherKickAccount,
    #[error("this device is linked to another one, which holds the key")]
    NotHolder,
}

/// Called on the messenger's runtime.
pub trait MessengerListener: Send + Sync {
    fn on_message(&self, peer: String, message: Message);
    fn on_status(&self, peer: String, id: String, status: MessageStatus);
    fn on_relays(&self, connected: u32, total: u32);
    fn on_contact(&self, contact: ContactInfo);
    /// A contact came on screen or left (`last_seen`: when they were last there, UNIX seconds).
    fn on_presence(&self, _peer: String, _online: bool, _last_seen: u64) {}
    /// Someone not proven yet wrote: held as a request (check their Kick bio: proven, it goes in).
    fn on_request(&self, _contact: ContactInfo) {}
    /// Wake these devices (POST anything to each UnifiedPush URL): a message for them is on the relays.
    fn on_wake(&self, _urls: Vec<String>) {}
    /// The code shown was scanned: this device is now the other's. The messenger is done: open it
    /// again (the rest of the history comes then).
    fn on_linked(&self) {}
    /// The device this one is linked to took it off its list: nothing new reaches it.
    fn on_unlinked(&self) {}
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContactInfo {
    /// Their identity key (hex): the conversation's id.
    pub identity: String,
    pub kick_id: i64,
    pub kick_name: String,
    pub devices: u32,
    pub verified: bool,
    pub key_changed: bool,
    /// They proved the Kick account is theirs (its bio carries their code).
    pub kick_verified: bool,
    /// They ask strangers for their message key.
    pub key_required: bool,
    /// I have their key (it goes inside my messages to them).
    pub has_key: bool,
    /// They turned my message down for a wrong (or missing) key: tries left (0: no more).
    pub key_rejected: Option<u8>,
}

/// Messages held from someone not proven yet.
#[derive(Debug, Clone)]
pub struct RequestInfo {
    pub contact: ContactInfo,
    pub messages: Vec<Message>,
}

/// Whether a contact is on screen now, and when they last were.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Presence {
    pub online: bool,
    pub last_seen: u64,
}

#[derive(Debug, Clone)]
pub struct ConversationInfo {
    pub contact: ContactInfo,
    pub last: Option<Message>,
    pub unread: u32,
    /// How it is handled here (muted, pinned, ...).
    pub prefs: ChatPrefs,
}

#[derive(Debug, Clone)]
pub struct MyIdentity {
    pub identity: String,
    pub npub: String,
    pub device: String,
    pub device_name: String,
    pub kick_id: i64,
    pub kick_name: String,
    pub devices: Vec<Device>,
}

struct Query {
    events: Vec<Event>,
    eose: HashSet<usize>,
    done: Option<oneshot::Sender<()>>,
}

struct Inner {
    handle: Handle,
    store: Store,
    state: Mutex<State>,
    /// The identity key, when this device holds it (made or imported here); a linked device has
    /// only its public half.
    identity: Option<Keys>,
    identity_pk: PublicKey,
    device: Keys,
    listener: Arc<dyn MessengerListener>,
    pool: Mutex<Option<Arc<Pool>>>,
    dirty: AtomicBool,
    seq: AtomicU64,
    queries: Mutex<HashMap<String, Query>>,
    /// Wraps no relay took yet: wrap id → (peer, message id, the wrap).
    outbox: Mutex<HashMap<String, (String, String, Event)>>,
    directory: Mutex<Option<Event>>,
    running: AtomicBool,
    /// Reset: nothing is written any more.
    wiped: AtomicBool,
    /// Contacts' devices on screen: peer → device → (online, when heard).
    presence: Mutex<HashMap<String, HashMap<String, (bool, u64)>>>,
    /// When each push endpoint was woken last (URL → UNIX seconds).
    woke: Mutex<HashMap<String, u64>>,
    /// This user is on screen (the app says so).
    present: AtomicBool,
    /// When they left the screen last (UNIX seconds, 0 = not this run).
    left_at: AtomicU64,
    /// The chat open on this device: its presence is asked for.
    watching: Mutex<Option<String>>,
    /// Peers with my chat open: peer → when they asked (they hear my changes until [`WATCH_FOR`]).
    watchers: Mutex<HashMap<String, u64>>,
    /// When I last answered a peer.
    replied: Mutex<HashMap<String, u64>>,
    /// Ephemeral wraps already read (each relay hands them over).
    eph_seen: Mutex<std::collections::VecDeque<EventId>>,
    /// "Delivered" receipts waiting a moment to go out together: peer → message ids.
    receipts: Mutex<HashMap<String, Vec<String>>>,
    receipts_due: AtomicBool,
    /// When new requests came lately (UNIX seconds): at most [`NEW_REQUESTS_PER_HOUR`] an hour.
    new_requests: Mutex<std::collections::VecDeque<u64>>,
}

#[derive(Clone)]
pub struct Messenger {
    inner: Arc<Inner>,
}

impl Messenger {
    /// Opens the messenger kept in `dir` under `key` (made the first time: new identity and device keys).
    pub fn open(
        handle: Handle,
        dir: PathBuf,
        key: [u8; 32],
        device_name: String,
        listener: Arc<dyn MessengerListener>,
    ) -> Result<Messenger, MessengerError> {
        let store = Store::new(&dir, &key);
        let mut state = match store.load()? {
            Some(s) => s,
            None => {
                let identity = Keys::generate();
                let device = Keys::generate();
                let now = Timestamp::now().as_secs();
                State {
                    identity_sk: identity.secret_key().to_secret_hex(),
                    device_sk: device.secret_key().to_secret_hex(),
                    device_name: device_name.clone(),
                    devices: vec![Device { pk: device.public_key().to_hex(), name: device_name.clone(), added: now, kem: None }],
                    relays: DEFAULT_RELAYS.iter().map(|s| s.to_string()).collect(),
                    ..Default::default()
                }
            }
        };
        if FIRST_RELAYS.iter().all(|r| state.relays.iter().any(|x| x == r)) {
            // Never changed by hand: the defaults added since (a backup relay) join.
            for r in DEFAULT_RELAYS {
                if !state.relays.iter().any(|x| x == r) {
                    state.relays.push(r.to_string());
                }
            }
        }
        if state.relays.is_empty() {
            state.relays = DEFAULT_RELAYS.iter().map(|s| s.to_string()).collect();
        }
        rotate_kem(&mut state, Timestamp::now().as_secs());
        let (identity, identity_pk) = if state.identity_sk.is_empty() && !state.identity_pk.is_empty() {
            (None, PublicKey::from_hex(&state.identity_pk).map_err(|_| MessengerError::InvalidKey)?)
        } else {
            let k = Keys::parse(&state.identity_sk).map_err(|_| MessengerError::InvalidKey)?;
            let pk = k.public_key();
            (Some(k), pk)
        };
        let device = Keys::parse(&state.device_sk).map_err(|_| MessengerError::InvalidKey)?;
        store.save(&state)?;
        let inner = Arc::new(Inner {
            handle,
            store,
            state: Mutex::new(state),
            identity,
            identity_pk,
            device,
            listener,
            pool: Mutex::new(None),
            dirty: AtomicBool::new(false),
            seq: AtomicU64::new(1),
            queries: Mutex::new(HashMap::new()),
            outbox: Mutex::new(HashMap::new()),
            directory: Mutex::new(None),
            running: AtomicBool::new(false),
            wiped: AtomicBool::new(false),
            presence: Mutex::new(HashMap::new()),
            woke: Mutex::new(HashMap::new()),
            present: AtomicBool::new(false),
            left_at: AtomicU64::new(0),
            watching: Mutex::new(None),
            watchers: Mutex::new(HashMap::new()),
            replied: Mutex::new(HashMap::new()),
            eph_seen: Mutex::new(std::collections::VecDeque::new()),
            receipts: Mutex::new(HashMap::new()),
            receipts_due: AtomicBool::new(false),
            new_requests: Mutex::new(std::collections::VecDeque::new()),
        });
        // Saves batched changes every few seconds.
        let weak = Arc::downgrade(&inner);
        inner.handle.spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(3)).await;
                let Some(i) = weak.upgrade() else { return };
                i.save_if_dirty();
            }
        });
        // The open chat's presence, asked again before the answer goes stale.
        let weak = Arc::downgrade(&inner);
        inner.handle.spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(ASK_EVERY)).await;
                let Some(i) = weak.upgrade() else { return };
                i.rotate_kem_if_due();
                let peer = i.watching.lock().unwrap().clone();
                if let Some(peer) = peer {
                    if i.running.load(Ordering::SeqCst) {
                        i.send_presence(&peer, true);
                    }
                }
            }
        });
        Ok(Messenger { inner })
    }

    pub fn me(&self) -> MyIdentity {
        let s = self.inner.state.lock().unwrap();
        MyIdentity {
            identity: self.inner.identity_pk.to_hex(),
            npub: self.inner.identity_pk.to_bech32().unwrap_or_default(),
            device: self.inner.device.public_key().to_hex(),
            device_name: s.device_name.clone(),
            kick_id: s.kick_id,
            kick_name: s.kick_name.clone(),
            devices: s.devices.clone(),
        }
    }

    /// The signed-in Kick account: what this user's directory names. Published when it changes
    /// (and every few days).
    pub fn set_kick_account(&self, kick_id: i64, kick_name: String) {
        if kick_id <= 0 {
            return;
        }
        let changed = {
            let mut s = self.inner.state.lock().unwrap();
            let changed = s.kick_id != kick_id || s.kick_name != kick_name;
            s.kick_id = kick_id;
            s.kick_name = kick_name;
            changed
        };
        if changed {
            self.inner.state.lock().unwrap().directory_published = 0;
            self.inner.dirty.store(true, Ordering::Relaxed);
        }
        self.inner.publish_directory_if_due();
    }

    pub fn start(&self) {
        if self.inner.running.swap(true, Ordering::SeqCst) {
            return;
        }
        let urls = self.inner.state.lock().unwrap().relays.clone();
        let (pool, mut events) = Pool::start(&self.inner.handle, urls);
        let pool = Arc::new(pool);
        *self.inner.pool.lock().unwrap() = Some(pool.clone());
        let since = self.inner.state.lock().unwrap().inbox_since;
        pool.subscribe(SUB_INBOX, &[proto::inbox_filter(self.inner.device.public_key(), since)]);
        // Presence: ephemeral, only from now on.
        pool.subscribe(
            SUB_PRESENCE,
            &[Filter::new().kind(Kind::Custom(proto::KIND_EPHEMERAL_WRAP)).pubkey(self.inner.device.public_key()).since(Timestamp::now())],
        );
        self.inner.subscribe_contacts();
        // The own directory first: another device holding the identity may have changed it.
        let this = self.inner.clone();
        self.inner.handle.spawn(async move {
            let me = this.identity_pk;
            let events = this.query(vec![proto::directory_filter_by_identity([me])], Duration::from_secs(6)).await;
            if let Some(p) = events.iter().filter_map(proto::parse_directory).filter(|p| p.identity == me).max_by_key(|p| p.created_at) {
                this.adopt_own(&p);
            }
            this.publish_directory_if_due();
            this.tell_push_all();
        });
        let weak = Arc::downgrade(&self.inner);
        self.inner.handle.spawn(async move {
            while let Some(ev) = events.recv().await {
                let Some(inner) = weak.upgrade() else { return };
                inner.on_relay_event(ev);
            }
        });
    }

    /// Disconnects (the state stays).
    pub fn stop(&self) {
        self.set_present(false);
        self.inner.running.store(false, Ordering::SeqCst);
        self.inner.pool.lock().unwrap().take();
        self.inner.save_if_dirty();
        self.inner.listener.on_relays(0, 0);
    }

    pub fn relays(&self) -> Vec<String> {
        self.inner.state.lock().unwrap().relays.clone()
    }

    /// Other relays (applied at the next start).
    pub fn set_relays(&self, relays: Vec<String>) {
        let clean: Vec<String> = relays
            .into_iter()
            .map(|r| r.trim().to_string())
            .filter(|r| r.starts_with("wss://") || r.starts_with("ws://"))
            .collect();
        if clean.is_empty() {
            return;
        }
        self.inner.state.lock().unwrap().relays = clean;
        self.inner.dirty.store(true, Ordering::Relaxed);
        if self.inner.running.load(Ordering::SeqCst) {
            self.stop();
            self.start();
        }
    }

    /// The KCIKTV user behind a Kick account, looked up on the relays. The first identity found is pinned
    /// (trust on first use); a later different one comes back flagged `key_changed` until verified.
    pub async fn find_kick_user(&self, kick_id: i64, bio: Option<String>) -> Option<ContactInfo> {
        let events = self.inner.query(vec![proto::directory_filter_by_kick(kick_id)], Duration::from_secs(6)).await;
        let mut newest: HashMap<PublicKey, Profile> = HashMap::new();
        for e in &events {
            if let Some(p) = proto::parse_directory(e) {
                if p.directory.kick_id != kick_id || p.identity == self.inner.identity_pk {
                    continue;
                }
                match newest.get(&p.identity) {
                    Some(old) if old.created_at >= p.created_at => {}
                    _ => {
                        newest.insert(p.identity, p);
                    }
                }
            }
        }
        if newest.is_empty() {
            return None;
        }
        // The one whose code is in the account's bio is the account's owner, whoever came first.
        let proven = bio.as_deref().and_then(|bio| newest.values().find(|p| proto::bio_has_code(bio, &proto::bio_code(&p.identity, kick_id))).cloned());
        let pinned = self.inner.state.lock().unwrap().kick_pins.get(&kick_id).cloned();
        let chosen = proven
            .clone()
            .or_else(|| pinned.as_ref().and_then(|pin| newest.values().find(|p| &p.identity.to_hex() == pin).cloned()))
            .unwrap_or_else(|| newest.values().max_by_key(|p| p.created_at).cloned().unwrap());
        let changed = pinned.as_ref().map(|pin| pin != &chosen.identity.to_hex()).unwrap_or(false);
        let mut info = self.inner.apply_profile(&chosen, changed);
        if proven.is_some() {
            info = self.inner.mark_kick_verified(&info.identity).unwrap_or(info);
            self.inner.release(&info.identity);
        }
        self.inner.subscribe_contacts();
        Some(info)
    }

    /// The code this user puts in their Kick bio (none before the Kick account is known).
    pub fn my_kick_code(&self) -> Option<String> {
        let kick_id = self.inner.state.lock().unwrap().kick_id;
        (kick_id > 0).then(|| proto::bio_code(&self.inner.identity_pk, kick_id))
    }

    /// A contact's Kick bio, as Kick shows it now: proven when it carries their code.
    pub fn check_kick_bio(&self, peer: &str, bio: &str) -> bool {
        let Ok(pk) = PublicKey::from_hex(peer) else { return false };
        let kick_id = match self.inner.state.lock().unwrap().contacts.get(peer) {
            Some(c) if c.kick_id > 0 => c.kick_id,
            _ => return false,
        };
        if !proto::bio_has_code(bio, &proto::bio_code(&pk, kick_id)) {
            return false;
        }
        if let Some(info) = self.inner.mark_kick_verified(peer) {
            self.inner.listener.on_contact(info);
        }
        self.inner.release(peer);
        true
    }

    /// Messages held from people not proven yet, newest request first.
    pub fn requests(&self) -> Vec<RequestInfo> {
        let s = self.inner.state.lock().unwrap();
        let mut out: Vec<RequestInfo> = s
            .requests
            .iter()
            .filter(|(_, m)| !m.is_empty())
            .filter_map(|(peer, m)| Some(RequestInfo { contact: contact_info(peer, s.contacts.get(peer)?), messages: m.clone() }))
            .collect();
        out.sort_by_key(|r| std::cmp::Reverse(r.messages.last().map(|m| m.at).unwrap_or(0)));
        out
    }

    /// Lets someone's messages in (now and from now on).
    pub fn accept_request(&self, peer: &str) {
        if let Some(c) = self.inner.state.lock().unwrap().contacts.get_mut(peer) {
            c.accepted = true;
        }
        self.inner.dirty.store(true, Ordering::Relaxed);
        self.inner.release(peer);
        self.inner.tell_push_if_due(peer);
    }

    /// Drops someone's held messages (they can write again: another request).
    pub fn delete_request(&self, peer: &str) {
        self.inner.state.lock().unwrap().requests.remove(peer);
        self.inner.dirty.store(true, Ordering::Relaxed);
    }

    /// This device's push endpoint (UnifiedPush), if any.
    pub fn push_endpoint(&self) -> Option<String> {
        self.inner.state.lock().unwrap().push_url.clone()
    }

    /// A new push endpoint (or none): those told the old one hear it; others when they next write or
    /// are written to (only people who may write ever get it).
    pub fn set_push_endpoint(&self, url: Option<String>) {
        let url = url.filter(|u| proto::push_url_ok(u));
        let told: Vec<String> = {
            let mut s = self.inner.state.lock().unwrap();
            if s.push_url == url {
                return;
            }
            s.push_url = url.clone();
            let told = s.push_told.keys().cloned().collect();
            s.push_told.clear();
            told
        };
        self.inner.dirty.store(true, Ordering::Relaxed);
        for peer in told {
            if url.is_some() {
                self.inner.tell_push_if_due(&peer);
            } else {
                self.inner.send_peer_control(&peer, proto::Control::Push { url: None });
            }
        }
        // Turned on: everyone I talk with learns it now, not only at the next message.
        self.inner.tell_push_all();
    }

    /// Whether not everyone may write straight in (the rest: requests).
    pub fn only_verified(&self) -> bool {
        self.write_policy() != WritePolicy::Everyone
    }

    pub fn set_only_verified(&self, on: bool) {
        self.set_write_policy(if on { WritePolicy::Contacts } else { WritePolicy::Everyone });
    }

    pub fn write_policy(&self) -> WritePolicy {
        self.inner.state.lock().unwrap().policy()
    }

    /// Who may write straight in. Held requests the new setting lets in come in now; with
    /// `Nobody` they are dropped.
    pub fn set_write_policy(&self, policy: WritePolicy) {
        self.inner.apply_write_policy(policy);
        self.inner.state.lock().unwrap().privacy_at = Timestamp::now().as_secs();
        self.inner.tell_privacy();
    }
}

impl Inner {
    fn apply_write_policy(self: &Arc<Self>, policy: WritePolicy) {
        let held: Vec<String> = {
            let mut s = self.state.lock().unwrap();
            s.write_policy = Some(policy);
            s.allow_unverified = policy == WritePolicy::Everyone;
            if policy == WritePolicy::Nobody {
                s.requests.clear();
            }
            s.requests.keys().cloned().collect()
        };
        self.dirty.store(true, Ordering::Relaxed);
        for peer in held {
            self.release(&peer);
        }
    }
}

impl Messenger {
    /// The user is on screen (or left): those with my chat open hear it (unless presence is off).
    pub fn set_present(&self, on: bool) {
        if self.inner.present.swap(on, Ordering::SeqCst) == on {
            return;
        }
        if !on {
            self.inner.left_at.store(Timestamp::now().as_secs(), Ordering::SeqCst);
        }
        self.inner.tell_watchers();
        // Back on screen with a chat open: ask again (the last answer may be old).
        if on {
            let peer = self.inner.watching.lock().unwrap().clone();
            if let Some(peer) = peer {
                self.inner.send_presence(&peer, true);
            }
        }
    }

    /// The chat open on this device (`None`: none): only its presence is asked for.
    pub fn watch_presence(&self, peer: Option<String>) {
        let changed = {
            let mut w = self.inner.watching.lock().unwrap();
            let changed = *w != peer;
            *w = peer.clone();
            changed
        };
        if let (true, Some(peer)) = (changed, peer) {
            self.inner.send_presence(&peer, true);
        }
    }

    /// Whether a contact is on screen, and when they last were.
    pub fn presence(&self, peer: &str) -> Presence {
        let now = Timestamp::now().as_secs();
        let last_seen = self.inner.state.lock().unwrap().contacts.get(peer).map(|c| c.last_seen).unwrap_or(0);
        if self.inner.state.lock().unwrap().hide_presence {
            return Presence { online: false, last_seen: 0 };
        }
        let online = self.inner.online(peer, now);
        Presence { online, last_seen }
    }

    pub fn share_presence(&self) -> bool {
        !self.inner.state.lock().unwrap().hide_presence
    }

    /// Presence on or off (off: none sent, none shown).
    pub fn set_share_presence(&self, on: bool) {
        let was = {
            let mut s = self.inner.state.lock().unwrap();
            let was = !s.hide_presence;
            s.hide_presence = !on;
            was
        };
        self.inner.dirty.store(true, Ordering::Relaxed);
        if was && !on {
            // Last word to those looking: not here (and no time).
            self.inner.tell_watchers_off();
            self.inner.presence.lock().unwrap().clear();
        } else if !was && on {
            let peer = self.inner.watching.lock().unwrap().clone();
            if let Some(peer) = peer {
                self.inner.send_presence(&peer, true);
            }
        }
    }

    /// Sends `text` to a contact (by identity). The message comes back at once as Pending; its
    /// status follows as relays take it.
    pub fn send(&self, peer: &str, text: &str, reply_to: Option<String>) -> Result<Message, MessengerError> {
        let peer_pk = PublicKey::from_hex(peer).map_err(|_| MessengerError::UnknownContact)?;
        // Writing to them lets their answers in.
        let held = {
            let mut s = self.inner.state.lock().unwrap();
            match s.contacts.get_mut(peer) {
                Some(c) if !c.accepted => {
                    c.accepted = true;
                    true
                }
                _ => false,
            }
        };
        if held {
            self.inner.release(peer);
        }
        self.inner.tell_push_if_due(peer);
        let recipients = {
            let s = self.inner.state.lock().unwrap();
            if !s.contacts.contains_key(peer) {
                return Err(MessengerError::UnknownContact);
            }
            let mut r = contact_targets(&s, peer);
            // My other devices get a copy too.
            r.extend(own_targets(&s, &self.inner.device.public_key().to_hex()));
            r
        };
        if recipients.is_empty() {
            return Err(MessengerError::UnknownContact);
        }
        let their_key = self.inner.state.lock().unwrap().contacts.get(peer).and_then(|c| c.their_key.clone());
        let out = proto::seal_message_keyed(
            &self.inner.device,
            &self.inner.identity_pk,
            &peer_pk,
            text,
            reply_to.as_deref(),
            their_key.as_deref(),
            &recipients,
        )?;
        let msg = Message {
            id: out.id.clone(),
            mine: true,
            text: text.to_string(),
            at: out.created_at,
            status: MsgStatus::Pending,
            reply_to,
        };
        {
            let mut s = self.inner.state.lock().unwrap();
            s.push_message(peer, msg.clone());
        }
        self.inner.dirty.store(true, Ordering::Relaxed);
        let pool = self.inner.pool.lock().unwrap().clone();
        {
            let mut outbox = self.inner.outbox.lock().unwrap();
            for (_, wrap) in &out.wraps {
                outbox.insert(wrap.id.to_hex(), (peer.to_string(), out.id.clone(), wrap.clone()));
            }
        }
        if let Some(pool) = pool {
            for (_, wrap) in &out.wraps {
                pool.publish(wrap);
            }
        }
        // Nothing took it in a while: failed (it is still sent again on the next connect).
        let weak = Arc::downgrade(&self.inner);
        let (peer_s, id) = (peer.to_string(), out.id.clone());
        self.inner.handle.spawn(async move {
            tokio::time::sleep(Duration::from_secs(20)).await;
            if let Some(i) = weak.upgrade() {
                let still = i.outbox.lock().unwrap().values().any(|(_, m, _)| *m == id);
                if still {
                    i.set_status(&peer_s, &id, MsgStatus::Failed);
                }
            }
        });
        Ok(msg)
    }

    pub fn contact(&self, peer: &str) -> Option<ContactInfo> {
        let s = self.inner.state.lock().unwrap();
        s.contacts.get(peer).map(|c| contact_info(peer, c))
    }

    /// Conversations, the latest first.
    pub fn conversations(&self) -> Vec<ConversationInfo> {
        let s = self.inner.state.lock().unwrap();
        let mut list: Vec<ConversationInfo> = s
            .conversations
            .iter()
            .filter_map(|(peer, msgs)| {
                let c = s.contacts.get(peer)?;
                Some(ConversationInfo {
                    contact: contact_info(peer, c),
                    last: msgs.last().cloned(),
                    unread: s.unread.get(peer).copied().unwrap_or(0),
                    prefs: s.chat_prefs.get(peer).cloned().unwrap_or_default(),
                })
            })
            .collect();
        // Pinned first (the latest pinned on top), then the latest message first.
        list.sort_by_key(|c| (std::cmp::Reverse(c.prefs.pinned_at), std::cmp::Reverse(c.last.as_ref().map(|m| m.at).unwrap_or(0))));
        list
    }

    /// My message key (4 digits), if strangers are asked for one.
    pub fn write_key(&self) -> Option<String> {
        self.inner.state.lock().unwrap().write_key.clone()
    }

    /// Asks strangers for a key (4 digits) or not (None); my directory says so (never the key).
    /// Returns false for a key that isn't 4 digits.
    pub fn set_write_key(&self, key: Option<String>) -> bool {
        if let Some(k) = &key {
            if k.len() != 4 || !k.bytes().all(|b| b.is_ascii_digit()) {
                return false;
            }
        }
        {
            let mut s = self.inner.state.lock().unwrap();
            if s.write_key == key {
                return true;
            }
            s.write_key = key;
            // Republished now: the directory tells whether a key is asked.
            s.directory_published = 0;
            s.privacy_at = Timestamp::now().as_secs();
        }
        self.inner.dirty.store(true, Ordering::Relaxed);
        *self.inner.directory.lock().unwrap() = None;
        self.inner.publish_directory_if_due();
        self.inner.tell_privacy();
        true
    }

    /// A new random message key (not set; see [`Messenger::set_write_key`]).
    pub fn new_write_key() -> String {
        use rand_core::RngCore;
        let n = rand_core::OsRng.next_u32() % 10_000;
        format!("{n:04}")
    }

    /// Their message key, as the user typed it (None: forget it).
    pub fn set_contact_key(&self, peer: &str, key: Option<String>) {
        let key = key.map(|k| k.trim().to_string()).filter(|k| !k.is_empty() && k.len() <= 16);
        if let Some(c) = self.inner.state.lock().unwrap().contacts.get_mut(peer) {
            c.their_key = key;
            // A new try: the old "wrong key" goes (theirs tells again if this one is wrong too).
            if c.key_rejected != Some(0) {
                c.key_rejected = None;
            }
        }
        self.inner.dirty.store(true, Ordering::Relaxed);
    }

    pub fn chat_prefs(&self, peer: &str) -> ChatPrefs {
        self.inner.state.lock().unwrap().chat_prefs.get(peer).cloned().unwrap_or_default()
    }

    /// Sets how a conversation is handled here (only on this device). Blocking also drops what
    /// they had waiting as a request.
    pub fn set_chat_prefs(&self, peer: &str, prefs: ChatPrefs) {
        let block_changed = {
            let mut s = self.inner.state.lock().unwrap();
            if prefs.blocked {
                s.requests.remove(peer);
            }
            let was = s.is_blocked(peer);
            if prefs.is_default() {
                s.chat_prefs.remove(peer);
            } else {
                s.chat_prefs.insert(peer.to_string(), prefs.clone());
            }
            if was != prefs.blocked {
                s.privacy_at = Timestamp::now().as_secs();
            }
            was != prefs.blocked
        };
        self.inner.dirty.store(true, Ordering::Relaxed);
        // Blocked (or not) on my other devices too.
        if block_changed {
            self.inner.tell_privacy();
        }
    }

    /// Whether a message from them should alert here now (not blocked, not muted).
    pub fn alerts(&self, peer: &str) -> bool {
        let p = self.chat_prefs(peer);
        !p.blocked && !p.muted(Timestamp::now().as_secs())
    }

    /// Empties a conversation here (it stays in the list).
    pub fn clear_conversation(&self, peer: &str) {
        let mut s = self.inner.state.lock().unwrap();
        if let Some(list) = s.conversations.get_mut(peer) {
            list.clear();
        }
        s.unread.remove(peer);
        self.inner.dirty.store(true, Ordering::Relaxed);
    }

    /// Deletes one message here (theirs keeps it).
    pub fn delete_message(&self, peer: &str, id: &str) -> bool {
        let mut s = self.inner.state.lock().unwrap();
        let Some(list) = s.conversations.get_mut(peer) else { return false };
        let before = list.len();
        list.retain(|m| m.id != id);
        let gone = list.len() != before;
        if gone {
            self.inner.dirty.store(true, Ordering::Relaxed);
        }
        gone
    }

    /// Up to `limit` messages before `before` (all newest when none), oldest first.
    pub fn messages(&self, peer: &str, before: Option<u64>, limit: u32) -> Vec<Message> {
        let s = self.inner.state.lock().unwrap();
        let Some(list) = s.conversations.get(peer) else { return Vec::new() };
        let end = match before {
            Some(t) => list.iter().position(|m| m.at >= t).unwrap_or(list.len()),
            None => list.len(),
        };
        let start = end.saturating_sub(limit as usize);
        list[start..end].to_vec()
    }

    pub fn unread_total(&self) -> u32 {
        self.inner.state.lock().unwrap().unread.values().sum()
    }

    /// The conversation was read here: their messages count read, and "read" goes to them (unless
    /// read receipts are off) and to my other devices.
    pub fn mark_read(&self, peer: &str) {
        let (ids, hide) = {
            let mut s = self.inner.state.lock().unwrap();
            let mut had = s.unread.remove(peer).is_some();
            if let Some(p) = s.chat_prefs.get_mut(peer) {
                if p.marked_unread {
                    p.marked_unread = false;
                    had = true;
                }
            }
            if s.chat_prefs.get(peer).map(|p| p.is_default()).unwrap_or(false) {
                s.chat_prefs.remove(peer);
            }
            let mut ids = Vec::new();
            if let Some(list) = s.conversations.get_mut(peer) {
                for m in list.iter_mut().rev() {
                    if !m.mine && m.status == MsgStatus::Received {
                        m.status = MsgStatus::Read;
                        ids.push(m.id.clone());
                    }
                }
            }
            if had || !ids.is_empty() {
                self.inner.dirty.store(true, Ordering::Relaxed);
            }
            ids.truncate(RECEIPT_IDS);
            (ids, s.hide_read_receipts)
        };
        if !ids.is_empty() {
            self.inner.send_receipt(peer, true, ids, !hide);
        }
    }

    pub fn share_read_receipts(&self) -> bool {
        !self.inner.state.lock().unwrap().hide_read_receipts
    }

    /// Read receipts on or off; off works both ways (none sent, none shown).
    pub fn set_share_read_receipts(&self, on: bool) {
        self.inner.state.lock().unwrap().hide_read_receipts = !on;
        self.inner.dirty.store(true, Ordering::Relaxed);
    }

    /// Deletes a conversation here, and they are a stranger again: what they write next is a
    /// request (or dropped, as the settings say), not straight in. Blocking stops them for good.
    pub fn delete_conversation(&self, peer: &str) {
        let mut s = self.inner.state.lock().unwrap();
        s.conversations.remove(peer);
        s.unread.remove(peer);
        s.requests.remove(peer);
        s.push_told.remove(peer);
        if let Some(c) = s.contacts.get_mut(peer) {
            c.accepted = false;
            c.verified = false;
            c.key_strikes = 0;
        }
        if let Some(p) = s.chat_prefs.get_mut(peer) {
            // Pinned, muted, marked: gone with it (a block stays).
            *p = ChatPrefs { blocked: p.blocked, ..Default::default() };
        }
        s.chat_prefs.retain(|_, p| !p.is_default());
        self.inner.dirty.store(true, Ordering::Relaxed);
    }

    /// The 60-digit code both sides see the same when no one is in between.
    pub fn safety_code(&self, peer: &str) -> Option<String> {
        let pk = PublicKey::from_hex(peer).ok()?;
        Some(proto::safety_code(&self.inner.identity_pk, &pk))
    }

    /// Marks a contact verified (the safety code compared, or the Kick check passed).
    pub fn set_verified(&self, peer: &str, verified: bool) {
        let info = {
            let mut s = self.inner.state.lock().unwrap();
            let Some(c) = s.contacts.get_mut(peer) else { return };
            c.verified = verified;
            if verified {
                c.key_changed = false;
                let kid = c.kick_id;
                s.kick_pins.insert(kid, peer.to_string());
            }
            s.contacts.get(peer).map(|c| contact_info(peer, c))
        };
        self.inner.dirty.store(true, Ordering::Relaxed);
        if let Some(i) = info {
            self.inner.listener.on_contact(i);
        }
        if verified {
            self.inner.release(peer);
        }
    }

    /// Links a new device (the browser extension, a desktop) from the code it shows: it joins
    /// this user's directory and gets the contacts and history, sealed for it alone.
    pub fn link_device(&self, offer: &str) -> Result<Device, MessengerError> {
        let o = proto::parse_link_offer(offer).ok_or(MessengerError::InvalidLink)?;
        if self.inner.identity.is_none() {
            return Err(MessengerError::NotHolder);
        }
        let pool = self.inner.pool().ok_or(MessengerError::Offline)?;
        let device = Device { pk: o.device.to_hex(), name: o.name.clone(), added: Timestamp::now().as_secs(), kem: None };
        let (base, history) = {
            let mut s = self.inner.state.lock().unwrap();
            if s.kick_id <= 0 {
                return Err(MessengerError::NoKickAccount);
            }
            if !s.devices.iter().any(|d| d.pk == device.pk) {
                if s.devices.len() >= proto::MAX_DEVICES {
                    return Err(MessengerError::TooManyDevices);
                }
                s.devices.push(device.clone());
            }
            s.directory_published = 0;
            let contacts = s
                .contacts
                .iter()
                .map(|(id, c)| proto::GrantContact {
                    identity: id.clone(),
                    kick_id: c.kick_id,
                    kick_name: c.kick_name.clone(),
                    devices: c.devices.clone(),
                    verified: c.verified,
                    kick_verified: c.kick_verified,
                })
                .collect();
            // The busiest conversations first: they keep the most when it doesn't all fit.
            let mut convs: Vec<(&String, &Vec<Message>)> = s.conversations.iter().filter(|(_, m)| !m.is_empty()).collect();
            convs.sort_by_key(|(_, m)| std::cmp::Reverse(m.last().map(|x| x.at).unwrap_or(0)));
            let history = convs
                .into_iter()
                .map(|(peer, msgs)| proto::GrantConversation {
                    peer: peer.clone(),
                    messages: msgs
                        .iter()
                        .map(|m| proto::GrantMessage { id: m.id.clone(), mine: m.mine, text: m.text.clone(), at: m.at, reply_to: m.reply_to.clone() })
                        .collect(),
                })
                .collect();
            let base = proto::LinkGrant {
                v: 1,
                identity: self.inner.identity_pk.to_hex(),
                kick_id: s.kick_id,
                kick_name: s.kick_name.clone(),
                contacts,
                ..Default::default()
            };
            (base, history)
        };
        self.inner.dirty.store(true, Ordering::Relaxed);
        // The directory first (signed again with the new device), then the grants.
        *self.inner.directory.lock().unwrap() = None;
        self.inner.publish_directory_if_due();
        for g in proto::link_grants(&base, history) {
            let wrap = proto::seal_link_grant(&self.inner.device, &o.device.into(), &o.secret, &g)?;
            // Kept until a relay takes it (sent again on reconnect); no message waits on it.
            self.inner.outbox.lock().unwrap().insert(wrap.id.to_hex(), (String::new(), format!("link:{}", g.part), wrap.clone()));
            pool.publish(&wrap);
        }
        Ok(device)
    }

    /// Takes a linked device off this user's directory: it gets nothing new from then on.
    pub fn remove_device(&self, pk: &str) -> bool {
        if pk == self.inner.device.public_key().to_hex() {
            return false;
        }
        let removed = {
            let mut s = self.inner.state.lock().unwrap();
            let before = s.devices.len();
            s.devices.retain(|d| d.pk != pk);
            let removed = s.devices.len() != before;
            if removed {
                s.directory_published = 0;
            }
            removed
        };
        if removed {
            self.inner.dirty.store(true, Ordering::Relaxed);
            *self.inner.directory.lock().unwrap() = None;
            self.inner.publish_directory_if_due();
        }
        removed
    }

    /// The identity sealed under `password`, to take to another device (its text or QR).
    pub fn export_identity(&self, password: &str) -> Result<String, MessengerError> {
        let identity = self.inner.identity.as_ref().ok_or(MessengerError::NotHolder)?;
        Ok(proto::export_key(identity, password)?)
    }

    /// Linked to another device (its identity, scanned there) rather than holding the key.
    pub fn is_linked(&self) -> bool {
        self.inner.identity.is_none()
    }

    /// The code this device shows for a phone to scan (`kciktv-link:1:…`): the phone then makes it
    /// one of its devices and sends the contacts and history. The same code for half an hour.
    pub fn link_offer(&self) -> String {
        let now = Timestamp::now().as_secs();
        let (secret, name) = {
            let mut s = self.inner.state.lock().unwrap();
            let fresh = s.link.as_ref().is_some_and(|l| now.saturating_sub(l.at) < 30 * 60);
            if !fresh {
                use rand_core::RngCore;
                let mut bytes = [0u8; 16];
                rand_core::OsRng.fill_bytes(&mut bytes);
                let secret: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
                s.link = Some(crate::store::PendingLink { secret, at: now, done: Vec::new(), parts: 0 });
            }
            (s.link.as_ref().unwrap().secret.clone(), s.device_name.clone())
        };
        self.inner.dirty.store(true, Ordering::Relaxed);
        self.inner.save_if_dirty();
        proto::link_offer(&self.inner.device.public_key(), &secret, &name)
    }

    /// Takes over an identity exported elsewhere (same Kick account), dropping the old identity's contacts and
    /// history here; returns the identity (hex). Reopen the messenger after.
    pub async fn import_identity(&self, text: &str, password: &str) -> Result<String, MessengerError> {
        let keys = proto::import_key(text, password).map_err(|e| match e {
            proto::ProtoError::Invalid("wrong password") => MessengerError::WrongPassword,
            _ => MessengerError::NotAKey,
        })?;
        let identity = keys.public_key();
        if identity == self.inner.identity_pk {
            return Ok(identity.to_hex());
        }
        let kick_id = self.inner.state.lock().unwrap().kick_id;
        let events = self.inner.query(vec![proto::directory_filter_by_identity([identity])], Duration::from_secs(6)).await;
        let newest = events.iter().filter_map(proto::parse_directory).filter(|p| p.identity == identity).max_by_key(|p| p.created_at);
        if let Some(p) = &newest {
            if kick_id > 0 && p.directory.kick_id != kick_id {
                return Err(MessengerError::OtherKickAccount);
            }
        }
        let device = Keys::generate();
        let now = Timestamp::now().as_secs();
        let state = {
            let old = self.inner.state.lock().unwrap();
            let mut devices = newest.as_ref().map(|p| p.directory.devices.clone()).unwrap_or_default();
            devices.push(Device { pk: device.public_key().to_hex(), name: old.device_name.clone(), added: now, kem: None });
            if devices.len() > proto::MAX_DEVICES {
                return Err(MessengerError::TooManyDevices);
            }
            State {
                identity_sk: keys.secret_key().to_secret_hex(),
                device_sk: device.secret_key().to_secret_hex(),
                device_name: old.device_name.clone(),
                kick_id: old.kick_id,
                kick_name: old.kick_name.clone(),
                devices,
                devices_at: newest.as_ref().map(|p| p.created_at).unwrap_or(0),
                relays: old.relays.clone(),
                hide_presence: old.hide_presence,
                hide_read_receipts: old.hide_read_receipts,
                allow_unverified: old.allow_unverified,
                write_policy: old.write_policy,
                write_key: old.write_key.clone(),
                privacy_at: old.privacy_at,
                chat_prefs: old.chat_prefs.clone(),
                // This device's endpoint stays; the new identity's contacts learn it as they write.
                push_url: old.push_url.clone(),
                ..Default::default()
            }
        };
        let mut state = state;
        rotate_kem(&mut state, now);
        self.stop();
        // Nothing of the old state is written after this.
        self.inner.wiped.store(true, Ordering::SeqCst);
        self.inner.store.save(&state)?;
        Ok(identity.to_hex())
    }

    /// Forgets keys, contacts and messages (a new identity next time).
    pub fn reset(&self) {
        self.stop();
        self.inner.wiped.store(true, Ordering::SeqCst);
        self.inner.store.wipe();
        self.inner.dirty.store(false, Ordering::Relaxed);
    }

    /// Writes pending changes now (the app going to the background).
    pub fn flush(&self) {
        self.inner.save_if_dirty();
    }
}

/// A contact's devices as wrap targets (with their ML-KEM keys).
fn contact_targets(s: &State, peer: &str) -> Vec<proto::To> {
    let Some(c) = s.contacts.get(peer) else { return Vec::new() };
    c.devices.iter().filter_map(|d| Some(proto::To { pk: PublicKey::from_hex(d).ok()?, kem: c.kems.get(d).cloned() })).collect()
}

/// A link grant's contacts and history taken in (what is here already stays).
fn merge_grant(s: &mut State, g: &proto::LinkGrant) {
    for c in &g.contacts {
        let talked = g.history.iter().any(|h| h.peer == c.identity);
        let x = s.contacts.entry(c.identity.clone()).or_default();
        x.kick_id = c.kick_id;
        x.kick_name = c.kick_name.clone();
        if !c.devices.is_empty() {
            x.devices = c.devices.clone();
        }
        x.verified |= c.verified;
        x.kick_verified |= c.kick_verified;
        // Someone talked to there is let in here too.
        x.accepted |= talked;
        s.kick_pins.entry(c.kick_id).or_insert_with(|| c.identity.clone());
    }
    for conv in &g.history {
        let list = s.conversations.entry(conv.peer.clone()).or_default();
        for m in &conv.messages {
            if list.iter().any(|x| x.id == m.id) {
                continue;
            }
            list.push(Message {
                id: m.id.clone(),
                mine: m.mine,
                text: m.text.clone(),
                at: m.at,
                status: if m.mine { MsgStatus::Sent } else { MsgStatus::Read },
                reply_to: m.reply_to.clone(),
            });
        }
        list.sort_by_key(|m| m.at);
        if conv.messages.iter().any(|m| m.mine) {
            if let Some(c) = s.contacts.get_mut(&conv.peer) {
                c.accepted = true;
            }
        }
    }
    let done = match s.link.as_mut() {
        Some(l) => {
            if !l.done.contains(&g.part) {
                l.done.push(g.part);
            }
            l.parts = g.parts.max(1);
            l.done.len() as u32 >= l.parts
        }
        None => false,
    };
    if done {
        s.link = None;
    }
}

fn own_targets(s: &State, me: &str) -> Vec<proto::To> {
    s.devices.iter().filter(|d| d.pk != me).filter_map(|d| Some(proto::To { pk: PublicKey::from_hex(&d.pk).ok()?, kem: d.kem.clone() })).collect()
}

/// A new ML-KEM key when the newest is a week old; ones past their keep time go (at least one
/// stays). The own directory entry carries the newest. Whether anything changed.
fn rotate_kem(s: &mut State, now: u64) -> bool {
    let due = s.kem_keys.last().map(|k| now.saturating_sub(k.created) >= proto::KEM_ROTATE).unwrap_or(true);
    if due {
        s.kem_keys.push(proto::KemSecret::generate(now));
    }
    let n = s.kem_keys.len();
    let mut i = 0;
    s.kem_keys.retain(|k| {
        i += 1;
        i == n || now.saturating_sub(k.created) < proto::KEM_KEEP
    });
    let mine = s.kem_keys.last().and_then(|k| k.public());
    let me = Keys::parse(&s.device_sk).map(|k| k.public_key().to_hex()).unwrap_or_default();
    let mut changed = due;
    for d in s.devices.iter_mut().filter(|d| d.pk == me) {
        if d.kem != mine {
            d.kem = mine.clone();
            changed = true;
        }
    }
    if changed {
        s.directory_published = 0;
    }
    changed
}

fn contact_info(peer: &str, c: &Contact) -> ContactInfo {
    ContactInfo {
        identity: peer.to_string(),
        kick_id: c.kick_id,
        kick_name: c.kick_name.clone(),
        devices: c.devices.len() as u32,
        verified: c.verified,
        key_changed: c.key_changed,
        kick_verified: c.kick_verified,
        key_required: c.key_required,
        has_key: c.their_key.is_some(),
        key_rejected: c.key_rejected,
    }
}

impl Inner {
    fn save_if_dirty(&self) {
        if self.wiped.load(Ordering::SeqCst) {
            return;
        }
        if self.dirty.swap(false, Ordering::Relaxed) {
            let snapshot = self.state.lock().unwrap().clone();
            if let Err(e) = self.store.save(&snapshot) {
                log::warn!("messenger: save failed: {e}");
                self.dirty.store(true, Ordering::Relaxed);
            }
        }
    }

    fn pool(&self) -> Option<Arc<Pool>> {
        self.pool.lock().unwrap().clone()
    }

    fn publish_directory_if_due(&self) {
        let (dir, due) = {
            let s = self.state.lock().unwrap();
            if s.kick_id <= 0 {
                return;
            }
            let now = Timestamp::now().as_secs();
            let due = now.saturating_sub(s.directory_published) > REPUBLISH_AFTER;
            (Directory::new(s.kick_id, s.kick_name.clone(), s.devices.clone()).with_key(s.write_key.is_some()), due)
        };
        let cached_ok = self.directory.lock().unwrap().is_some();
        if !due && cached_ok {
            return;
        }
        // Linked: the device holding the key signs it.
        let Some(identity) = &self.identity else { return };
        match proto::directory_event(identity, &dir) {
            Ok(ev) => {
                if let Some(pool) = self.pool() {
                    pool.publish(&ev);
                    if due {
                        let mut s = self.state.lock().unwrap();
                        s.directory_published = Timestamp::now().as_secs();
                        s.devices_at = s.devices_at.max(ev.created_at.as_secs());
                        self.dirty.store(true, Ordering::Relaxed);
                    }
                }
                *self.directory.lock().unwrap() = Some(ev);
            }
            Err(e) => log::warn!("messenger: directory: {e}"),
        }
    }

    /// The own directory as another device holding the identity signed it: its devices are taken
    /// over when it is newer (this device put back if it was left out).
    fn adopt_own(&self, p: &Profile) {
        if self.identity.is_none() {
            return self.adopt_own_linked(p);
        }
        let me = self.device.public_key().to_hex();
        let republish = {
            let mut s = self.state.lock().unwrap();
            if p.created_at <= s.devices_at {
                return;
            }
            s.devices_at = p.created_at;
            let mut devices = p.directory.devices.clone();
            let mine = s.kem_keys.last().and_then(|k| k.public());
            let missing = !devices.iter().any(|d| d.pk == me);
            if missing {
                devices.push(proto::Device { pk: me.clone(), name: s.device_name.clone(), added: Timestamp::now().as_secs(), kem: None });
                devices.truncate(proto::MAX_DEVICES);
            }
            // Mine as this device has it (the other holder may know an older one).
            let stale = devices.iter().any(|d| d.pk == me && d.kem != mine);
            for d in devices.iter_mut().filter(|d| d.pk == me) {
                d.kem = mine.clone();
            }
            s.devices = devices;
            if missing || stale {
                s.directory_published = 0;
            }
            missing || stale
        };
        self.dirty.store(true, Ordering::Relaxed);
        *self.directory.lock().unwrap() = None;
        if republish {
            self.publish_directory_if_due();
        }
    }

    fn subscribe_contacts(&self) {
        let ids: Vec<PublicKey> = {
            let s = self.state.lock().unwrap();
            // Mine too: another device holding the identity may change it.
            s.contacts.keys().filter_map(|k| PublicKey::from_hex(k).ok()).chain([self.identity_pk]).collect()
        };
        if let Some(pool) = self.pool() {
            if ids.is_empty() {
                pool.close(SUB_DIRS);
            } else {
                pool.subscribe(SUB_DIRS, &[proto::directory_filter_by_identity(ids)]);
            }
        }
    }

    async fn query(self: &Arc<Self>, filters: Vec<Filter>, wait: Duration) -> Vec<Event> {
        let Some(pool) = self.pool() else { return Vec::new() };
        let sub = format!("q{}", self.seq.fetch_add(1, Ordering::Relaxed));
        let (tx, rx) = oneshot::channel();
        self.queries.lock().unwrap().insert(sub.clone(), Query { events: Vec::new(), eose: HashSet::new(), done: Some(tx) });
        pool.query(&sub, &filters);
        let _ = tokio::time::timeout(wait, rx).await;
        pool.close(&sub);
        self.queries.lock().unwrap().remove(&sub).map(|q| q.events).unwrap_or_default()
    }

    fn on_relay_event(self: &Arc<Self>, ev: RelayEvent) {
        match ev {
            RelayEvent::Connected(i) | RelayEvent::Disconnected(i) => {
                if let Some(pool) = self.pool() {
                    self.listener.on_relays(pool.connected() as u32, pool.urls().len() as u32);
                    if matches!(ev, RelayEvent::Connected(_)) {
                        // What it may have missed: our directory, messages no relay took yet.
                        if let Some(d) = self.directory.lock().unwrap().clone() {
                            pool.publish_to(i, &d);
                        }
                        let wraps: Vec<Event> = self.outbox.lock().unwrap().values().map(|(_, _, w)| w.clone()).collect();
                        for w in wraps {
                            pool.publish_to(i, &w);
                        }
                    }
                }
            }
            RelayEvent::Event { relay: _, sub, event } => {
                if sub == SUB_INBOX {
                    self.on_wrap(*event);
                } else if sub == SUB_PRESENCE {
                    self.on_ephemeral(*event);
                } else if sub == SUB_DIRS {
                    if let Some(p) = proto::parse_directory(&event) {
                        if p.identity == self.identity_pk {
                            self.adopt_own(&p);
                            return;
                        }
                        let known = self.state.lock().unwrap().contacts.contains_key(&p.identity.to_hex());
                        if known {
                            let info = self.apply_profile(&p, false);
                            self.listener.on_contact(info);
                        }
                    }
                } else if let Some(q) = self.queries.lock().unwrap().get_mut(&sub) {
                    if !q.events.iter().any(|e| e.id == event.id) {
                        q.events.push(*event);
                    }
                }
            }
            RelayEvent::Eose { relay, sub } => {
                let total = self.pool().map(|p| p.urls().len()).unwrap_or(0);
                if let Some(q) = self.queries.lock().unwrap().get_mut(&sub) {
                    q.eose.insert(relay);
                    if q.eose.len() >= total {
                        if let Some(tx) = q.done.take() {
                            let _ = tx.send(());
                        }
                    }
                }
            }
            RelayEvent::Ok { id, accepted, message, .. } => {
                if accepted || message.starts_with("duplicate") {
                    let taken = self.outbox.lock().unwrap().remove(&id);
                    if let Some((peer, msg_id, wrap)) = taken {
                        // A message on a relay: the device it is for may sleep.
                        if !peer.is_empty() {
                            self.wake_for(&peer, &wrap);
                        }
                        // Where to wake me: on a relay now, so they will hear it.
                        if let Some(to) = msg_id.strip_prefix("push:") {
                            self.state.lock().unwrap().push_told.insert(to.to_string(), Timestamp::now().as_secs());
                            self.dirty.store(true, Ordering::Relaxed);
                        }
                        let rest = self.outbox.lock().unwrap().values().any(|(_, m, _)| *m == msg_id);
                        if !rest {
                            self.set_status(&peer, &msg_id, MsgStatus::Sent);
                        }
                    }
                }
            }
            RelayEvent::Closed { sub, message, .. } => {
                log::debug!("messenger: relay closed {sub}: {message}");
            }
        }
    }

    fn set_status(&self, peer: &str, id: &str, status: MsgStatus) {
        let changed = {
            let mut s = self.state.lock().unwrap();
            match s.conversations.get_mut(peer).and_then(|l| l.iter_mut().find(|m| m.id == id)) {
                // Only forward (a late relay answer never turns "read" back into "sent"); a
                // pending message may still fail.
                Some(m) if m.status.rank() < status.rank() || (m.status == MsgStatus::Pending && status == MsgStatus::Failed) => {
                    m.status = status;
                    true
                }
                _ => false,
            }
        };
        if changed {
            self.dirty.store(true, Ordering::Relaxed);
            self.listener.on_status(peer.to_string(), id.to_string(), status);
        }
    }

    /// A directory taken in: the contact's devices and name, pinned for their Kick account the first time.
    fn apply_profile(&self, p: &Profile, changed: bool) -> ContactInfo {
        let key = p.identity.to_hex();
        let mut s = self.state.lock().unwrap();
        let pinned_other = s.kick_pins.get(&p.directory.kick_id).map(|pin| pin != &key).unwrap_or(false);
        if !s.kick_pins.contains_key(&p.directory.kick_id) {
            s.kick_pins.insert(p.directory.kick_id, key.clone());
        }
        let c = s.contacts.entry(key.clone()).or_default();
        if p.created_at >= c.directory_at {
            if c.kick_id != 0 && c.kick_id != p.directory.kick_id {
                c.kick_verified = false;
            }
            c.kick_id = p.directory.kick_id;
            c.kick_name = p.directory.kick_name.clone();
            c.devices = p.directory.devices.iter().map(|d| d.pk.clone()).collect();
            c.kems = p.directory.devices.iter().filter_map(|d| d.kem.clone().map(|k| (d.pk.clone(), k))).collect();
            c.directory_at = p.created_at;
            c.key_required = p.directory.key;
        }
        if changed || pinned_other {
            c.key_changed = true;
            c.verified = false;
            c.kick_verified = false;
        }
        let info = contact_info(&key, c);
        drop(s);
        self.dirty.store(true, Ordering::Relaxed);
        info
    }

    fn on_wrap(self: &Arc<Self>, wrap: Event) {
        let fresh = {
            let mut s = self.state.lock().unwrap();
            let fresh = s.mark_seen(&wrap.id.to_hex());
            let t = wrap.created_at.as_secs();
            if fresh && t > s.inbox_since {
                s.inbox_since = t;
            }
            fresh
        };
        if !fresh {
            return;
        }
        self.dirty.store(true, Ordering::Relaxed);
        let kems = self.state.lock().unwrap().kem_keys.clone();
        let (sender, rumor) = match proto::unwrap(&self.device, &kems, &wrap) {
            Ok(x) => x,
            Err(e) => {
                log::debug!("messenger: a wrap didn't open: {e}");
                return;
            }
        };
        if rumor.kind == Kind::Custom(proto::KIND_LINK) {
            return self.on_link_grant(sender, rumor);
        }
        if rumor.kind == Kind::Custom(proto::KIND_CONTROL) {
            if let Ok(c) = proto::control_from_rumor(sender, rumor) {
                match c.control {
                    proto::Control::DeviceKem { .. } => self.on_device_kem(c),
                    proto::Control::Push { .. } => self.on_push(c),
                    proto::Control::Privacy { .. } => self.on_privacy(c),
                    proto::Control::KeyRejected { .. } => self.on_key_rejected(c),
                    _ => self.on_receipt(c),
                }
            }
            return;
        }
        let msg = match proto::message_from_rumor(sender, rumor) {
            Ok(m) => m,
            Err(_) => return,
        };
        let me = self.identity_pk;
        if msg.sender_identity == me {
            // My own message from another of my devices.
            let mine = self.state.lock().unwrap().devices.iter().any(|d| d.pk == msg.sender_device.to_hex());
            if !mine {
                return;
            }
            let peer = msg.to.to_hex();
            if self.state.lock().unwrap().contacts.contains_key(&peer) {
                self.deliver(&peer, &msg, true);
                return;
            }
            // Started on my other device: who they are comes from their directory.
            let this = self.clone();
            self.handle.spawn(async move {
                let events = this.query(vec![proto::directory_filter_by_identity([msg.to])], Duration::from_secs(6)).await;
                let best = events.iter().filter_map(proto::parse_directory).filter(|p| p.identity == msg.to).max_by_key(|p| p.created_at);
                if let Some(p) = best {
                    let info = this.apply_profile(&p, false);
                    this.listener.on_contact(info);
                    this.subscribe_contacts();
                    this.deliver(&peer, &msg, true);
                }
            });
            return;
        }
        if msg.to != me {
            return;
        }
        let peer = msg.sender_identity.to_hex();
        let known_device = {
            let s = self.state.lock().unwrap();
            s.contacts.get(&peer).map(|c| c.devices.contains(&msg.sender_device.to_hex())).unwrap_or(false)
        };
        if known_device {
            self.deliver(&peer, &msg, false);
            return;
        }
        // A new contact or a new device of theirs: their directory decides.
        let this = self.clone();
        self.handle.spawn(async move {
            let events = this.query(vec![proto::directory_filter_by_identity([msg.sender_identity])], Duration::from_secs(6)).await;
            let best = events.iter().filter_map(proto::parse_directory).filter(|p| p.identity == msg.sender_identity).max_by_key(|p| p.created_at);
            match best {
                Some(p) if p.directory.has_device(&msg.sender_device) => {
                    let info = this.apply_profile(&p, false);
                    this.listener.on_contact(info);
                    this.subscribe_contacts();
                    this.deliver(&peer, &msg, false);
                }
                _ => log::debug!("messenger: a message from a device not in its sender's directory was dropped"),
            }
        });
    }

    /// A contact proved their Kick account: marked, and pinned for it.
    fn mark_kick_verified(&self, peer: &str) -> Option<ContactInfo> {
        let info = {
            let mut s = self.state.lock().unwrap();
            let c = s.contacts.get_mut(peer)?;
            c.kick_verified = true;
            c.kick_verified_at = Timestamp::now().as_secs();
            let kid = c.kick_id;
            s.kick_pins.insert(kid, peer.to_string());
            s.contacts.get(peer).map(|c| contact_info(peer, c))
        };
        self.dirty.store(true, Ordering::Relaxed);
        info
    }

    fn online(&self, peer: &str, now: u64) -> bool {
        self.presence
            .lock()
            .unwrap()
            .get(peer)
            .map(|devs| devs.values().any(|(on, at)| *on && now.saturating_sub(*at) < WATCH_FOR))
            .unwrap_or(false)
    }

    /// This device's presence as it goes out.
    fn my_presence(&self, ask: bool) -> proto::Control {
        let online = self.present.load(Ordering::SeqCst);
        let seen = if online { Timestamp::now().as_secs() } else { self.left_at.load(Ordering::SeqCst) };
        proto::Control::Presence { online, seen, ask }
    }

    /// My change, to the peers that have my chat open now.
    fn tell_watchers(&self) {
        let now = Timestamp::now().as_secs();
        let peers: Vec<String> = {
            let mut w = self.watchers.lock().unwrap();
            w.retain(|_, at| now.saturating_sub(*at) < WATCH_FOR);
            w.keys().cloned().collect()
        };
        for p in peers {
            self.send_presence(&p, false);
        }
    }

    /// Presence turned off: the watchers hear "not here", with no time.
    fn tell_watchers_off(&self) {
        let peers: Vec<String> = self.watchers.lock().unwrap().drain().map(|(p, _)| p).collect();
        for p in peers {
            self.seal_and_publish(&p, &proto::Control::Presence { online: false, seen: 0, ask: false });
        }
    }

    /// My presence to a contact's devices (nothing when presence is off: it works both ways).
    fn send_presence(&self, peer: &str, ask: bool) {
        if self.state.lock().unwrap().hide_presence {
            return;
        }
        self.seal_and_publish(peer, &self.my_presence(ask));
    }

    fn seal_and_publish(&self, peer: &str, control: &proto::Control) {
        let Some(pool) = self.pool() else { return };
        let Ok(peer_pk) = PublicKey::from_hex(peer) else { return };
        let recipients = {
            let s = self.state.lock().unwrap();
            if !s.contacts.contains_key(peer) {
                return;
            }
            contact_targets(&s, peer)
        };
        match proto::seal_presence(&self.device, &self.identity_pk, &peer_pk, control, &recipients) {
            Ok(wraps) => {
                for (_, w) in wraps {
                    pool.publish(&w);
                }
            }
            Err(e) => log::debug!("messenger: presence: {e}"),
        }
    }

    fn on_ephemeral(self: &Arc<Self>, wrap: Event) {
        {
            let mut seen = self.eph_seen.lock().unwrap();
            if seen.contains(&wrap.id) {
                return;
            }
            seen.push_back(wrap.id);
            if seen.len() > 256 {
                seen.pop_front();
            }
        }
        let kems = self.state.lock().unwrap().kem_keys.clone();
        let Ok((sender, rumor)) = proto::unwrap_ephemeral(&self.device, &kems, &wrap) else { return };
        let Ok(c) = proto::control_from_rumor(sender, rumor) else { return };
        if c.to != self.identity_pk || c.sender_identity == self.identity_pk {
            return;
        }
        let peer = c.sender_identity.to_hex();
        // Only from a device in their directory; presence never looks anyone up.
        let known = self.state.lock().unwrap().contacts.get(&peer).map(|x| x.devices.contains(&c.sender_device.to_hex())).unwrap_or(false);
        if !known {
            return;
        }
        // Presence off here: theirs is not taken, mine not given. Nor to anyone not let in.
        {
            let s = self.state.lock().unwrap();
            if s.hide_presence || !s.may_write(&peer) || s.is_blocked(&peer) {
                return;
            }
        }
        let now = Timestamp::now().as_secs();
        match c.control {
            proto::Control::Presence { online, seen, ask } => {
                self.presence.lock().unwrap().entry(peer.clone()).or_default().insert(c.sender_device.to_hex(), (online, now));
                // Their clock, but never ahead of ours.
                let seen = if online { now } else { seen.min(now) };
                let last = {
                    let mut s = self.state.lock().unwrap();
                    match s.contacts.get_mut(&peer) {
                        Some(x) => {
                            if seen > x.last_seen {
                                x.last_seen = seen;
                            }
                            x.last_seen
                        }
                        None => seen,
                    }
                };
                self.dirty.store(true, Ordering::Relaxed);
                self.listener.on_presence(peer.clone(), self.online(&peer, now), last);
                if ask {
                    self.watchers.lock().unwrap().insert(peer.clone(), now);
                    let due = {
                        let mut r = self.replied.lock().unwrap();
                        let due = r.get(&peer).map(|t| now.saturating_sub(*t) >= ANSWER_GAP).unwrap_or(true);
                        if due {
                            r.insert(peer.clone(), now);
                        }
                        due
                    };
                    if due {
                        self.send_presence(&peer, false);
                    }
                }
            }
            _ => {}
        }
    }

    /// A contact's held messages go in (they're proven or let in now).
    fn release(self: &Arc<Self>, peer: &str) {
        let msgs = {
            let mut s = self.state.lock().unwrap();
            if !s.may_write(peer) {
                return;
            }
            s.requests.remove(peer).unwrap_or_default()
        };
        if msgs.is_empty() {
            return;
        }
        for m in msgs {
            let added = {
                let mut s = self.state.lock().unwrap();
                let added = s.push_message(peer, m.clone());
                if added {
                    *s.unread.entry(peer.to_string()).or_default() += 1;
                }
                added
            };
            if added {
                let id = m.id.clone();
                self.listener.on_message(peer.to_string(), m);
                self.queue_delivered(peer, &id);
            }
        }
        self.dirty.store(true, Ordering::Relaxed);
    }

    /// A new ML-KEM key, published, when the week is up.
    fn rotate_kem_if_due(&self) {
        let changed = rotate_kem(&mut self.state.lock().unwrap(), Timestamp::now().as_secs());
        if changed {
            self.dirty.store(true, Ordering::Relaxed);
            if self.identity.is_none() {
                self.offer_kem();
                return;
            }
            *self.directory.lock().unwrap() = None;
            self.publish_directory_if_due();
        }
    }

    /// Linked: my newest ML-KEM key to my other devices (the one holding the key puts it in the
    /// directory, so contacts seal for it).
    fn offer_kem(&self) {
        let (kem, recipients) = {
            let s = self.state.lock().unwrap();
            let Some(kem) = s.kem_keys.last().and_then(|k| k.public()) else { return };
            (kem, own_targets(&s, &self.device.public_key().to_hex()))
        };
        if recipients.is_empty() {
            return;
        }
        let me = self.identity_pk;
        let wraps = match proto::seal_control(&self.device, &me, &me, &proto::Control::DeviceKem { kem }, &recipients) {
            Ok(w) => w,
            Err(e) => {
                log::debug!("messenger: device kem: {e}");
                return;
            }
        };
        {
            let mut outbox = self.outbox.lock().unwrap();
            for (_, w) in &wraps {
                outbox.insert(w.id.to_hex(), (String::new(), "kem".into(), w.clone()));
            }
        }
        if let Some(pool) = self.pool() {
            for (_, w) in &wraps {
                pool.publish(w);
            }
        }
    }

    /// Linked: the own directory as the device holding the key signs it. Its devices are mine;
    /// my ML-KEM key missing there is sent to it; left off the list after the link: unlinked.
    fn adopt_own_linked(&self, p: &Profile) {
        let me = self.device.public_key().to_hex();
        let (removed, stale) = {
            let mut s = self.state.lock().unwrap();
            if p.created_at <= s.devices_at {
                return;
            }
            s.devices_at = p.created_at;
            s.devices = p.directory.devices.clone();
            s.kick_name = p.directory.kick_name.clone();
            let mine = s.kem_keys.last().and_then(|k| k.public());
            let listed = s.devices.iter().find(|d| d.pk == me);
            let removed = listed.is_none() && p.created_at > s.linked_at;
            let stale = listed.is_some_and(|d| d.kem != mine);
            (removed, stale)
        };
        self.dirty.store(true, Ordering::Relaxed);
        if removed {
            self.listener.on_unlinked();
        } else if stale {
            self.offer_kem();
        }
    }

    /// A grant for the code this device showed: the first makes it the other's (a new state, the
    /// messenger opened again); the rest bring more history.
    fn on_link_grant(self: &Arc<Self>, sender: PublicKey, rumor: UnsignedEvent) {
        let Some(secret) = self.state.lock().unwrap().link.as_ref().map(|l| l.secret.clone()) else { return };
        let g = match proto::link_grant_from_rumor(&rumor, &secret) {
            Ok(g) => g,
            Err(e) => {
                log::debug!("messenger: link grant: {e}");
                return;
            }
        };
        if self.identity.is_some() {
            let now = Timestamp::now().as_secs();
            let me = self.device.public_key().to_hex();
            let state = {
                let old = self.state.lock().unwrap();
                let mine = old.kem_keys.last().and_then(|k| k.public());
                let mut st = State {
                    identity_pk: g.identity.clone(),
                    linked_at: now,
                    device_sk: old.device_sk.clone(),
                    device_name: old.device_name.clone(),
                    kick_id: g.kick_id,
                    kick_name: g.kick_name.clone(),
                    devices: vec![
                        Device { pk: sender.to_hex(), name: String::new(), added: now, kem: None },
                        Device { pk: me, name: old.device_name.clone(), added: now, kem: mine },
                    ],
                    kem_keys: old.kem_keys.clone(),
                    relays: old.relays.clone(),
                    hide_presence: old.hide_presence,
                    hide_read_receipts: old.hide_read_receipts,
                    push_url: old.push_url.clone(),
                    seen: old.seen.clone(),
                    inbox_since: old.inbox_since,
                    link: old.link.clone(),
                    ..Default::default()
                };
                merge_grant(&mut st, &g);
                st
            };
            self.running.store(false, Ordering::SeqCst);
            self.pool.lock().unwrap().take();
            self.wiped.store(true, Ordering::SeqCst);
            if let Err(e) = self.store.save(&state) {
                log::warn!("messenger: saving the link failed: {e}");
                return;
            }
            self.listener.on_relays(0, 0);
            self.listener.on_linked();
            return;
        }
        if g.identity != self.identity_pk.to_hex() {
            return;
        }
        let infos: Vec<ContactInfo> = {
            let mut s = self.state.lock().unwrap();
            merge_grant(&mut s, &g);
            g.contacts.iter().filter_map(|c| s.contacts.get(&c.identity).map(|x| contact_info(&c.identity, x))).collect()
        };
        self.dirty.store(true, Ordering::Relaxed);
        self.subscribe_contacts();
        for info in infos {
            self.listener.on_contact(info);
        }
    }

    /// Who may write and my key, to my other devices (they take it when it is newer than theirs).
    fn tell_privacy(&self) {
        let (control, recipients) = {
            let s = self.state.lock().unwrap();
            let mut blocked: Vec<String> = s.chat_prefs.iter().filter(|(_, p)| p.blocked).map(|(k, _)| k.clone()).collect();
            blocked.sort();
            blocked.truncate(500);
            let control = proto::Control::Privacy { policy: s.policy().as_str().into(), key: s.write_key.clone(), blocked, at: s.privacy_at };
            (control, own_targets(&s, &self.device.public_key().to_hex()))
        };
        if recipients.is_empty() {
            return;
        }
        let me = self.identity_pk;
        let wraps = match proto::seal_control(&self.device, &me, &me, &control, &recipients) {
            Ok(w) => w,
            Err(e) => {
                log::debug!("messenger: privacy: {e}");
                return;
            }
        };
        {
            let mut outbox = self.outbox.lock().unwrap();
            for (_, w) in &wraps {
                outbox.insert(w.id.to_hex(), (String::new(), "privacy".into(), w.clone()));
            }
        }
        if let Some(pool) = self.pool() {
            for (_, w) in &wraps {
                pool.publish(w);
            }
        }
    }

    /// My message to them was turned down for its key: it failed, and the contact says so.
    fn on_key_rejected(&self, c: proto::IncomingControl) {
        let proto::Control::KeyRejected { id, left } = c.control else { return };
        let peer = c.sender_identity.to_hex();
        let (info, failed) = {
            let mut s = self.state.lock().unwrap();
            let device = c.sender_device.to_hex();
            let Some(contact) = s.contacts.get_mut(&peer) else { return };
            if !contact.devices.contains(&device) {
                return;
            }
            // Tries only go down (the answers may come in any order); a new key starts again.
            let left = left.min(KEY_STRIKES);
            contact.key_rejected = Some(contact.key_rejected.map_or(left, |old| old.min(left)));
            let info = contact_info(&peer, contact);
            let mut failed = false;
            if let Some(m) = s.conversations.get_mut(&peer).and_then(|l| l.iter_mut().find(|m| m.id == id && m.mine)) {
                if m.status != MsgStatus::Failed {
                    m.status = MsgStatus::Failed;
                    failed = true;
                }
            }
            (info, failed)
        };
        self.dirty.store(true, Ordering::Relaxed);
        if failed {
            self.listener.on_status(peer.clone(), id, MsgStatus::Failed);
        }
        self.listener.on_contact(info);
    }

    /// My other device changed who may write or my key: taken here when newer.
    fn on_privacy(self: &Arc<Self>, c: proto::IncomingControl) {
        let proto::Control::Privacy { policy, key, blocked, at } = c.control else { return };
        if c.sender_identity != self.identity_pk {
            return;
        }
        let Some(policy) = WritePolicy::parse(&policy) else { return };
        let key = key.filter(|k| k.len() == 4 && k.bytes().all(|b| b.is_ascii_digit()));
        let key_changed = {
            let mut s = self.state.lock().unwrap();
            let device = c.sender_device.to_hex();
            if !s.devices.iter().any(|d| d.pk == device) || at <= s.privacy_at {
                return;
            }
            s.privacy_at = at;
            // The same blocked people as there.
            let blocked: HashSet<String> = blocked.into_iter().filter(|p| p.len() == 64).take(500).collect();
            for (peer, p) in s.chat_prefs.iter_mut() {
                p.blocked = blocked.contains(peer);
            }
            for peer in &blocked {
                s.chat_prefs.entry(peer.clone()).or_default().blocked = true;
                s.requests.remove(peer);
            }
            s.chat_prefs.retain(|_, p| !p.is_default());
            let changed = s.write_key.is_some() != key.is_some();
            s.write_key = key;
            if changed {
                s.directory_published = 0;
            }
            changed
        };
        self.apply_write_policy(policy);
        if key_changed {
            *self.directory.lock().unwrap() = None;
            self.publish_directory_if_due();
        }
    }

    /// A linked device of mine (one that can't sign the directory) sends its ML-KEM key: it goes in.
    fn on_device_kem(&self, c: proto::IncomingControl) {
        let proto::Control::DeviceKem { kem } = c.control else { return };
        if c.sender_identity != self.identity_pk || kem.len() > 2048 {
            return;
        }
        let device = c.sender_device.to_hex();
        let changed = {
            let mut s = self.state.lock().unwrap();
            match s.devices.iter_mut().find(|d| d.pk == device) {
                Some(d) if d.kem.as_deref() != Some(kem.as_str()) => {
                    d.kem = Some(kem);
                    s.directory_published = 0;
                    true
                }
                _ => false,
            }
        };
        if changed {
            self.dirty.store(true, Ordering::Relaxed);
            *self.directory.lock().unwrap() = None;
            self.publish_directory_if_due();
        }
    }

    /// A contact's device tells where to wake it (or stops).
    fn on_push(&self, c: proto::IncomingControl) {
        let proto::Control::Push { url } = c.control else { return };
        let me = self.identity_pk;
        if c.to != me || c.sender_identity == me {
            return;
        }
        let (peer, device) = (c.sender_identity.to_hex(), c.sender_device.to_hex());
        {
            let mut s = self.state.lock().unwrap();
            let Some(ct) = s.contacts.get_mut(&peer) else { return };
            if !ct.devices.contains(&device) {
                return;
            }
            match url {
                Some(u) if proto::push_url_ok(&u) => {
                    ct.push.insert(device, u);
                }
                _ => {
                    ct.push.remove(&device);
                }
            }
        }
        self.dirty.store(true, Ordering::Relaxed);
    }

    /// My push endpoint to someone who may write (once a week at most, or after it changed).
    fn tell_push_if_due(&self, peer: &str) {
        let now = Timestamp::now().as_secs();
        let tag = format!("push:{peer}");
        let url = {
            let s = self.state.lock().unwrap();
            let Some(url) = s.push_url.clone() else { return };
            if !s.may_write(peer) || s.push_told.get(peer).map(|t| now.saturating_sub(*t) < PUSH_RETELL).unwrap_or(false) {
                return;
            }
            url
        };
        // Told once a relay has it (a closed app may never get there): one on its way is enough.
        if self.outbox.lock().unwrap().values().any(|(_, t, _)| *t == tag) {
            return;
        }
        self.send_control_tagged(peer, proto::Control::Push { url: Some(url) }, Some(tag));
    }

    /// Everyone I have a conversation with (who may write) learns where to wake this device, unless told lately.
    fn tell_push_all(&self) {
        let peers: Vec<String> = {
            let s = self.state.lock().unwrap();
            if s.push_url.is_none() {
                return;
            }
            s.conversations.keys().cloned().collect()
        };
        for peer in peers {
            self.tell_push_if_due(&peer);
        }
    }

    /// The device a message wrap is for gets woken, unless it is on screen or was woken just now.
    fn wake_for(&self, peer: &str, wrap: &Event) {
        let Some(device) = wrap.tags.public_keys().next().map(|p| p.to_hex()) else { return };
        let Some(url) = self.state.lock().unwrap().contacts.get(peer).and_then(|c| c.push.get(&device).cloned()) else { return };
        // Woken even when it looked online: it may have closed a moment ago (an open app ignores it).
        let now = Timestamp::now().as_secs();
        {
            let mut woke = self.woke.lock().unwrap();
            if woke.get(&url).map(|t| now.saturating_sub(*t) < WAKE_GAP).unwrap_or(false) {
                return;
            }
            woke.insert(url.clone(), now);
        }
        self.listener.on_wake(vec![url]);
    }

    /// A control to the peer's devices, kept until a relay takes it.
    fn send_peer_control(&self, peer: &str, control: proto::Control) {
        self.send_control_tagged(peer, control, None);
    }

    fn send_control_tagged(&self, peer: &str, control: proto::Control, tag: Option<String>) {
        let Ok(peer_pk) = PublicKey::from_hex(peer) else { return };
        let recipients = contact_targets(&self.state.lock().unwrap(), peer);
        if recipients.is_empty() {
            return;
        }
        let wraps = match proto::seal_control(&self.device, &self.identity_pk, &peer_pk, &control, &recipients) {
            Ok(w) => w,
            Err(e) => {
                log::debug!("messenger: control: {e}");
                return;
            }
        };
        let tag = tag.unwrap_or_else(|| format!("control:{}", wraps.first().map(|(_, w)| w.id.to_hex()).unwrap_or_default()));
        {
            let mut outbox = self.outbox.lock().unwrap();
            for (_, w) in &wraps {
                outbox.insert(w.id.to_hex(), (String::new(), tag.clone(), w.clone()));
            }
        }
        if let Some(pool) = self.pool() {
            for (_, w) in &wraps {
                pool.publish(w);
            }
        }
    }

    /// A receipt control: theirs moves my messages on; mine (from my other device) reads theirs here.
    fn on_receipt(self: &Arc<Self>, c: proto::IncomingControl) {
        let proto::Control::Receipt { read, ids } = c.control else { return };
        let me = self.identity_pk;
        let device = c.sender_device.to_hex();
        if c.sender_identity == me {
            // Read on my other device.
            let peer = c.to.to_hex();
            let mut s = self.state.lock().unwrap();
            if !read || !s.devices.iter().any(|d| d.pk == device) {
                return;
            }
            let mut changed = Vec::new();
            if let Some(list) = s.conversations.get_mut(&peer) {
                for m in list.iter_mut().filter(|m| !m.mine && m.status == MsgStatus::Received && ids.contains(&m.id)) {
                    m.status = MsgStatus::Read;
                    changed.push(m.id.clone());
                }
            }
            let left = s.conversations.get(&peer).map(|l| l.iter().filter(|m| !m.mine && m.status == MsgStatus::Received).count() as u32).unwrap_or(0);
            if left == 0 {
                s.unread.remove(&peer);
            } else if let Some(u) = s.unread.get_mut(&peer) {
                *u = (*u).min(left);
            }
            drop(s);
            self.dirty.store(true, Ordering::Relaxed);
            for id in changed {
                self.listener.on_status(peer.clone(), id, MsgStatus::Read);
            }
            return;
        }
        if c.to != me {
            return;
        }
        let peer = c.sender_identity.to_hex();
        let (known, hide) = {
            let s = self.state.lock().unwrap();
            (s.contacts.get(&peer).map(|x| x.devices.contains(&device)).unwrap_or(false), s.hide_read_receipts)
        };
        if !known {
            return;
        }
        // Read receipts off here: theirs show as "delivered".
        let status = if read && !hide { MsgStatus::Read } else { MsgStatus::Delivered };
        for id in ids.iter().take(RECEIPT_IDS) {
            self.set_status(&peer, id, status);
        }
    }

    /// A receipt to the peer's devices (when `to_peer`) and my other devices (read ones only).
    fn send_receipt(&self, peer: &str, read: bool, ids: Vec<String>, to_peer: bool) {
        let Ok(peer_pk) = PublicKey::from_hex(peer) else { return };
        let me = self.device.public_key().to_hex();
        let recipients: Vec<proto::To> = {
            let s = self.state.lock().unwrap();
            let mut r = Vec::new();
            if to_peer {
                r.extend(contact_targets(&s, peer));
            }
            if read {
                r.extend(own_targets(&s, &me));
            }
            r
        };
        if recipients.is_empty() {
            return;
        }
        let control = proto::Control::Receipt { read, ids };
        let wraps = match proto::seal_control(&self.device, &self.identity_pk, &peer_pk, &control, &recipients) {
            Ok(w) => w,
            Err(e) => {
                log::debug!("messenger: receipt: {e}");
                return;
            }
        };
        // Kept until a relay takes it (no message status behind it).
        let tag = format!("receipt:{}", wraps.first().map(|(_, w)| w.id.to_hex()).unwrap_or_default());
        {
            let mut outbox = self.outbox.lock().unwrap();
            for (_, w) in &wraps {
                outbox.insert(w.id.to_hex(), (String::new(), tag.clone(), w.clone()));
            }
        }
        if let Some(pool) = self.pool() {
            for (_, w) in &wraps {
                pool.publish(w);
            }
        }
    }

    /// "Delivered" for a message from them, sent with the others that arrive meanwhile.
    fn queue_delivered(self: &Arc<Self>, peer: &str, id: &str) {
        self.receipts.lock().unwrap().entry(peer.to_string()).or_default().push(id.to_string());
        if self.receipts_due.swap(true, Ordering::SeqCst) {
            return;
        }
        let weak = Arc::downgrade(self);
        self.handle.spawn(async move {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            let Some(i) = weak.upgrade() else { return };
            i.receipts_due.store(false, Ordering::SeqCst);
            let all: Vec<(String, Vec<String>)> = i.receipts.lock().unwrap().drain().collect();
            for (peer, mut ids) in all {
                // Read here meanwhile: those go as "read" (from mark_read) already.
                let unread: Vec<String> = {
                    let s = i.state.lock().unwrap();
                    let list = s.conversations.get(&peer);
                    ids.retain(|id| list.map(|l| l.iter().any(|m| &m.id == id && m.status == MsgStatus::Received)).unwrap_or(false));
                    ids
                };
                let mut ids = unread;
                if ids.len() > RECEIPT_IDS {
                    ids.drain(0..ids.len() - RECEIPT_IDS);
                }
                if !ids.is_empty() {
                    i.send_receipt(&peer, false, ids, true);
                }
            }
        });
    }

    /// Room for one more new request this hour (counted when there is).
    fn take_new_request(&self) -> bool {
        let now = Timestamp::now().as_secs();
        let mut q = self.new_requests.lock().unwrap();
        while q.front().map(|t| now.saturating_sub(*t) > 3600).unwrap_or(false) {
            q.pop_front();
        }
        if q.len() >= NEW_REQUESTS_PER_HOUR {
            return false;
        }
        q.push_back(now);
        true
    }

    fn deliver(self: &Arc<Self>, peer: &str, m: &proto::Incoming, mine: bool) {
        // Blocked here: theirs are dropped (nothing told back).
        if !mine && self.state.lock().unwrap().is_blocked(peer) {
            return;
        }
        // A stranger, when I ask for a message key: theirs must match (else dropped; three wrong
        // ones and they are ignored for good).
        if !mine {
            let mut s = self.state.lock().unwrap();
            if !s.knows(peer) {
                if let Some(k) = s.write_key.clone() {
                    let strikes = s.contacts.get(peer).map(|c| c.key_strikes).unwrap_or(KEY_STRIKES);
                    if strikes >= KEY_STRIKES {
                        return;
                    }
                    if m.key.as_deref() != Some(k.as_str()) {
                        let strikes = match s.contacts.get_mut(peer) {
                            Some(c) => {
                                c.key_strikes = c.key_strikes.saturating_add(1);
                                c.key_strikes
                            }
                            None => KEY_STRIKES,
                        };
                        self.dirty.store(true, Ordering::Relaxed);
                        drop(s);
                        // They hear it was turned down (and how many tries are left); after the
                        // last one, nothing more (guessing gets them nowhere).
                        let left = KEY_STRIKES.saturating_sub(strikes);
                        self.send_peer_control(peer, proto::Control::KeyRejected { id: m.id.clone(), left });
                        return;
                    }
                }
            }
        }
        let msg = Message {
            id: m.id.clone(),
            mine,
            text: m.text.clone(),
            at: m.created_at,
            status: if mine { MsgStatus::Sent } else { MsgStatus::Received },
            reply_to: m.reply_to.clone(),
        };
        // Not proven yet: held as a request (no notification, no receipt; nothing told back).
        if !mine {
            let held = {
                let mut s = self.state.lock().unwrap();
                if s.may_write(peer) {
                    None
                } else if s.policy() == WritePolicy::Nobody {
                    // Nobody new may reach me: dropped, not even a request.
                    Some(None)
                } else if !s.requests.contains_key(peer) && !self.take_new_request() {
                    // Too many new strangers this hour: dropped (a flood can't fill the list).
                    Some(None)
                } else {
                    if !s.requests.contains_key(peer) && s.requests.len() >= MAX_REQUESTS {
                        // The oldest request goes.
                        let oldest = s.requests.iter().min_by_key(|(_, l)| l.last().map(|x| x.at).unwrap_or(0)).map(|(p, _)| p.clone());
                        if let Some(p) = oldest {
                            s.requests.remove(&p);
                        }
                    }
                    let list = s.requests.entry(peer.to_string()).or_default();
                    if list.iter().any(|x| x.id == msg.id) {
                        Some(None)
                    } else {
                        list.push(msg.clone());
                        list.sort_by_key(|x| x.at);
                        if list.len() > REQUEST_MESSAGES {
                            let extra = list.len() - REQUEST_MESSAGES;
                            list.drain(0..extra);
                        }
                        Some(s.contacts.get(peer).map(|c| contact_info(peer, c)))
                    }
                }
            };
            if let Some(info) = held {
                self.dirty.store(true, Ordering::Relaxed);
                if let Some(info) = info {
                    self.listener.on_request(info);
                }
                return;
            }
        } else if let Some(c) = self.state.lock().unwrap().contacts.get_mut(peer) {
            // Written to from my other device: their answers come in.
            c.accepted = true;
        }
        let added = {
            let mut s = self.state.lock().unwrap();
            let added = s.push_message(peer, msg.clone());
            if added && !mine {
                *s.unread.entry(peer.to_string()).or_default() += 1;
            }
            added
        };
        if added {
            self.dirty.store(true, Ordering::Relaxed);
            let id = msg.id.clone();
            self.listener.on_message(peer.to_string(), msg);
            if !mine {
                self.queue_delivered(peer, &id);
                self.tell_push_if_due(peer);
            }
        }
        if mine {
            // Answered from my other device: what they wrote meanwhile comes in.
            self.release(peer);
        }
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.save_if_dirty();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Quiet(Mutex<Vec<String>>);
    impl MessengerListener for Quiet {
        fn on_message(&self, peer: String, m: Message) {
            self.0.lock().unwrap().push(format!("{peer}:{}", m.text));
        }
        fn on_status(&self, _: String, _: String, _: MessageStatus) {}
        fn on_relays(&self, _: u32, _: u32) {}
        fn on_contact(&self, _: ContactInfo) {}
    }

    fn open(name: &str, rt: &tokio::runtime::Runtime) -> (Messenger, Arc<Quiet>) {
        let dir = std::env::temp_dir().join(format!("kcm-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let l = Arc::new(Quiet(Mutex::new(Vec::new())));
        let m = Messenger::open(rt.handle().clone(), dir, [3u8; 32], name.into(), l.clone()).unwrap();
        (m, l)
    }

    #[test]
    fn two_users_talk_without_relays() {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let (ali, _) = open("ali", &rt);
        let (berk, berk_heard) = open("berk", &rt);
        ali.set_kick_account(1, "ali".into());
        berk.set_kick_account(2, "berk".into());
        let ali_dir = ali.inner.directory.lock().unwrap().clone().unwrap();
        let berk_dir = berk.inner.directory.lock().unwrap().clone().unwrap();
        // Each finds the other (as the lookup would).
        let ali_seen = berk.inner.apply_profile(&proto::parse_directory(&ali_dir).unwrap(), false);
        let berk_seen = ali.inner.apply_profile(&proto::parse_directory(&berk_dir).unwrap(), false);
        assert_eq!(ali_seen.kick_name, "ali");

        let sent = ali.send(&berk_seen.identity, "selam berk", None).unwrap();
        // Berk's directory carries his ML-KEM key: the wrap to him is the post-quantum one.
        assert!(ali.inner.outbox.lock().unwrap().values().all(|(_, _, w)| w.content.starts_with("pq1.")));
        assert_eq!(sent.status, MsgStatus::Pending);
        let wraps: Vec<Event> = ali.inner.outbox.lock().unwrap().values().map(|(_, _, w)| w.clone()).collect();
        assert_eq!(wraps.len(), 1);
        // The relay hands it to Berk's device, twice.
        for _ in 0..2 {
            berk.inner.on_relay_event(RelayEvent::Event { relay: 0, sub: SUB_INBOX.into(), event: Box::new(wraps[0].clone()) });
        }
        // Ali isn't proven to Berk: a request, nothing in the conversation, nothing heard.
        assert!(berk.messages(&ali_seen.identity, None, 50).is_empty());
        assert_eq!(berk.unread_total(), 0);
        assert_eq!(berk_heard.0.lock().unwrap().len(), 0);
        let req = berk.requests();
        assert_eq!(req.len(), 1);
        assert_eq!(req[0].messages.len(), 1);
        // Berk lets him in.
        berk.accept_request(&ali_seen.identity);
        assert!(berk.requests().is_empty());
        let got = berk.messages(&ali_seen.identity, None, 50);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].text, "selam berk");
        assert!(!got[0].mine);
        assert_eq!(berk.unread_total(), 1);
        assert_eq!(berk_heard.0.lock().unwrap().len(), 1);
        // The relay's OK marks Ali's copy sent.
        ali.inner.on_relay_event(RelayEvent::Ok { relay: 0, id: wraps[0].id.to_hex(), accepted: true, message: String::new() });
        assert_eq!(ali.messages(&berk_seen.identity, None, 5)[0].status, MsgStatus::Sent);
        assert_eq!(ali.safety_code(&berk_seen.identity), berk.safety_code(&ali_seen.identity));
        ali.reset();
        berk.reset();
    }

    #[derive(Default)]
    struct Woken(Mutex<Vec<String>>);
    impl MessengerListener for Woken {
        fn on_message(&self, _: String, _: Message) {}
        fn on_status(&self, _: String, _: String, _: MessageStatus) {}
        fn on_relays(&self, _: u32, _: u32) {}
        fn on_contact(&self, _: ContactInfo) {}
        fn on_wake(&self, urls: Vec<String>) {
            self.0.lock().unwrap().extend(urls);
        }
    }

    #[test]
    fn push_endpoint_wakes_only_allowed() {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let open_w = |name: &str| {
            let dir = std::env::temp_dir().join(format!("kcm-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let l = Arc::new(Woken::default());
            (Messenger::open(rt.handle().clone(), dir, [5u8; 32], name.into(), l.clone()).unwrap(), l)
        };
        let (ali, ali_woke) = open_w("push-ali");
        let (berk, _) = open_w("push-berk");
        ali.set_kick_account(1, "ali".into());
        berk.set_kick_account(2, "berk".into());
        let ali_dir = ali.inner.directory.lock().unwrap().clone().unwrap();
        let berk_dir = berk.inner.directory.lock().unwrap().clone().unwrap();
        let ali_seen = berk.inner.apply_profile(&proto::parse_directory(&ali_dir).unwrap(), false);
        let berk_seen = ali.inner.apply_profile(&proto::parse_directory(&berk_dir).unwrap(), false);
        let drain = |m: &Messenger| -> Vec<(String, Event)> { m.inner.outbox.lock().unwrap().drain().map(|(_, (p, _, w))| (p, w)).collect() };
        // A relay takes all that waits.
        let flush = |m: &Messenger| -> Vec<Event> {
            let out: Vec<(String, Event)> = m.inner.outbox.lock().unwrap().iter().map(|(id, (_, _, w))| (id.clone(), w.clone())).collect();
            for (id, _) in &out {
                m.inner.on_relay_event(RelayEvent::Ok { relay: 0, id: id.clone(), accepted: true, message: String::new() });
            }
            out.into_iter().map(|(_, w)| w).collect()
        };

        // Not a valid endpoint: ignored.
        berk.set_push_endpoint(Some("http://plain".into()));
        assert_eq!(berk.push_endpoint(), None);
        berk.set_push_endpoint(Some("https://ntfy.example/upABC".into()));
        // Ali may not write yet: Berk tells no one.
        assert!(drain(&berk).is_empty());

        // Berk writes to Ali: Ali hears Berk's endpoint along with it.
        berk.send(&ali_seen.identity, "selam", None).unwrap();
        // Not on a relay yet: the next message doesn't tell it twice.
        berk.send(&ali_seen.identity, "orda mısın", None).unwrap();
        let out = flush(&berk);
        assert_eq!(out.len(), 3, "the endpoint and the two messages");
        for w in &out {
            ali.inner.on_relay_event(RelayEvent::Event { relay: 0, sub: SUB_INBOX.into(), event: Box::new(w.clone()) });
        }
        let berk_device = berk.inner.device.public_key().to_hex();
        assert_eq!(ali.inner.state.lock().unwrap().contacts[&berk_seen.identity].push.get(&berk_device).map(String::as_str), Some("https://ntfy.example/upABC"));
        // Told once: the next message carries no endpoint.
        berk.send(&ali_seen.identity, "naber", None).unwrap();
        assert_eq!(flush(&berk).len(), 1);

        // Ali answers: when a relay has it, Berk's phone is woken, once in a while.
        ali.send(&berk_seen.identity, "iyi", None).unwrap();
        let a1 = drain(&ali);
        ali.send(&berk_seen.identity, "sen?", None).unwrap();
        let a2 = drain(&ali);
        for (peer, w) in a1.iter().chain(a2.iter()) {
            ali.inner.outbox.lock().unwrap().insert(w.id.to_hex(), (peer.clone(), "m".into(), w.clone()));
            ali.inner.on_relay_event(RelayEvent::Ok { relay: 0, id: w.id.to_hex(), accepted: true, message: String::new() });
        }
        assert_eq!(*ali_woke.0.lock().unwrap(), vec!["https://ntfy.example/upABC".to_string()]);

        // Berk turns it off: Ali hears that too.
        berk.set_push_endpoint(None);
        let out = drain(&berk);
        assert_eq!(out.len(), 1);
        ali.inner.on_relay_event(RelayEvent::Event { relay: 0, sub: SUB_INBOX.into(), event: Box::new(out[0].1.clone()) });
        assert!(ali.inner.state.lock().unwrap().contacts[&berk_seen.identity].push.is_empty());

        // On again: Ali (a conversation) hears the new endpoint at once, not at the next message.
        berk.set_push_endpoint(Some("https://ntfy.example/upXYZ".into()));
        assert_eq!(drain(&berk).len(), 1);
        ali.reset();
        berk.reset();
    }

    #[test]
    fn message_key_and_write_policy() {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let open_k = |name: &str| {
            let dir = std::env::temp_dir().join(format!("kcm-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            Messenger::open(rt.handle().clone(), dir, [6u8; 32], name.into(), Arc::new(Seen::default())).unwrap()
        };
        let ali = open_k("key-ali");
        let berk = open_k("key-berk");
        ali.set_kick_account(1, "ali".into());
        berk.set_kick_account(2, "berk".into());
        // Ali asks strangers for a key: his directory says so (not the key).
        assert!(!ali.set_write_key(Some("12a4".into())));
        assert!(ali.set_write_key(Some("1234".into())));
        let ali_dir = ali.inner.directory.lock().unwrap().clone().unwrap();
        assert!(!ali_dir.content.contains("1234"));
        let berk_dir = berk.inner.directory.lock().unwrap().clone().unwrap();
        let ali_id = berk.inner.apply_profile(&proto::parse_directory(&ali_dir).unwrap(), false).identity;
        let berk_id = ali.inner.apply_profile(&proto::parse_directory(&berk_dir).unwrap(), false).identity;
        assert!(berk.contact(&ali_id).unwrap().key_required);
        let pass = |from: &Messenger, to: &Messenger| {
            let out: Vec<Event> = from.inner.outbox.lock().unwrap().drain().map(|(_, (_, _, w))| w).collect();
            for w in out {
                to.inner.on_relay_event(RelayEvent::Event { relay: 0, sub: SUB_INBOX.into(), event: Box::new(w) });
            }
        };
        let held = |m: &Messenger| m.requests().iter().map(|r| r.messages.len()).sum::<usize>();

        // No key: dropped. The right one: a request (Ali doesn't know Berk).
        berk.send(&ali_id, "selam", None).unwrap();
        pass(&berk, &ali);
        assert_eq!(held(&ali), 0);
        berk.set_contact_key(&ali_id, Some("1234".into()));
        berk.send(&ali_id, "selam, anahtar 1234", None).unwrap();
        pass(&berk, &ali);
        assert_eq!(held(&ali), 1);
        assert!(ali.conversations().is_empty());

        // Nobody new: the request goes, and nothing more comes.
        ali.set_write_policy(WritePolicy::Nobody);
        assert_eq!(held(&ali), 0);
        berk.send(&ali_id, "yine ben", None).unwrap();
        pass(&berk, &ali);
        assert_eq!(held(&ali), 0);

        // Ali writes to Berk: Berk is known now, his messages come in (no key needed).
        ali.send(&berk_id, "buyur", None).unwrap();
        berk.set_contact_key(&ali_id, None);
        berk.send(&ali_id, "tamam", None).unwrap();
        pass(&berk, &ali);
        assert_eq!(ali.messages(&berk_id, None, 10).iter().filter(|m| !m.mine).count(), 1);

        // Ali deletes the conversation: Berk is a stranger again (his next one is a request).
        ali.set_write_policy(WritePolicy::Contacts);
        ali.delete_conversation(&berk_id);
        berk.set_contact_key(&ali_id, Some("1234".into()));
        berk.send(&ali_id, "hala burdayım", None).unwrap();
        pass(&berk, &ali);
        assert!(ali.messages(&berk_id, None, 10).is_empty());
        assert_eq!(held(&ali), 1);

        // A stranger with three wrong keys is ignored even with the right one.
        let cem = open_k("key-cem");
        cem.set_kick_account(3, "cem".into());
        ali.set_write_policy(WritePolicy::Everyone);
        let cem_dir = cem.inner.directory.lock().unwrap().clone().unwrap();
        let ali_for_cem = cem.inner.apply_profile(&proto::parse_directory(&ali_dir).unwrap(), false).identity;
        let cem_id = ali.inner.apply_profile(&proto::parse_directory(&cem_dir).unwrap(), false).identity;
        // (Everyone counts as requests: no stranger writes straight in.)
        assert_eq!(ali.write_policy(), WritePolicy::Contacts);
        for k in ["0000", "1111", "2222", "1234"] {
            cem.set_contact_key(&ali_for_cem, Some(k.into()));
            cem.send(&ali_for_cem, "deneme", None).unwrap();
            pass(&cem, &ali);
        }
        assert!(ali.messages(&cem_id, None, 10).is_empty());
        assert!(ali.requests().iter().all(|r| r.contact.identity != cem_id));
        // Cem heard "wrong" for the first three (the last: no tries left), nothing for the fourth.
        pass(&ali, &cem);
        assert_eq!(cem.contact(&ali_for_cem).unwrap().key_rejected, Some(0));
        assert!(cem.messages(&ali_for_cem, None, 10).iter().take(3).all(|m| m.status == MessageStatus::Failed));
        ali.reset();
        berk.reset();
        cem.reset();
    }

    #[derive(Default)]
    struct Seen(Mutex<Vec<String>>);
    impl MessengerListener for Seen {
        fn on_message(&self, _: String, _: Message) {}
        fn on_status(&self, _: String, _: String, _: MessageStatus) {}
        fn on_relays(&self, _: u32, _: u32) {}
        fn on_contact(&self, _: ContactInfo) {}
        fn on_presence(&self, peer: String, online: bool, _: u64) {
            self.0.lock().unwrap().push(format!("{peer}:{online}"));
        }
    }

    #[test]
    fn linking_a_device_by_its_code() {
        use std::sync::atomic::AtomicU32;
        struct L(AtomicU32);
        impl MessengerListener for L {
            fn on_message(&self, _: String, _: Message) {}
            fn on_status(&self, _: String, _: String, _: MessageStatus) {}
            fn on_relays(&self, _: u32, _: u32) {}
            fn on_contact(&self, _: ContactInfo) {}
            fn on_linked(&self) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let dir = std::env::temp_dir().join(format!("kcm-desk-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let l = Arc::new(L(AtomicU32::new(0)));
        let desk = Messenger::open(rt.handle().clone(), dir.clone(), [5u8; 32], "Desk".into(), l.clone()).unwrap();
        assert!(!desk.is_linked());
        let offer = desk.link_offer();
        assert_eq!(offer, desk.link_offer(), "the same code for a while");
        let o = proto::parse_link_offer(&offer).unwrap();
        assert_eq!(o.device, desk.inner.device.public_key());
        assert_eq!(o.name, "Desk");

        // The phone: its identity, one contact, and the history in a second part.
        let phone_id = Keys::generate();
        let phone_dev = Keys::generate();
        let peer = Keys::generate().public_key().to_hex();
        let first = proto::LinkGrant {
            v: 1,
            identity: phone_id.public_key().to_hex(),
            kick_id: 7,
            kick_name: "ali".into(),
            contacts: vec![proto::GrantContact { identity: peer.clone(), kick_id: 9, kick_name: "berk".into(), devices: vec![Keys::generate().public_key().to_hex()], verified: false, kick_verified: true }],
            history: Vec::new(),
            part: 0,
            parts: 2,
        };
        let second = proto::LinkGrant {
            contacts: Vec::new(),
            history: vec![proto::GrantConversation {
                peer: peer.clone(),
                messages: vec![
                    proto::GrantMessage { id: "a".repeat(64), mine: true, text: "selam".into(), at: 100, reply_to: None },
                    proto::GrantMessage { id: "b".repeat(64), mine: false, text: "naber".into(), at: 101, reply_to: None },
                ],
            }],
            part: 1,
            ..first.clone()
        };
        let to: proto::To = o.device.into();
        // Another code's grant: nothing happens.
        let other = proto::seal_link_grant(&phone_dev, &to, &"0".repeat(32), &first).unwrap();
        desk.inner.on_wrap(other);
        assert_eq!(l.0.load(Ordering::SeqCst), 0);
        desk.inner.on_wrap(proto::seal_link_grant(&phone_dev, &to, &o.secret, &first).unwrap());
        assert_eq!(l.0.load(Ordering::SeqCst), 1);
        drop(desk);

        // Opened again: the phone's identity, without its key; the rest of the history comes in.
        let l2 = Arc::new(L(AtomicU32::new(0)));
        let desk = Messenger::open(rt.handle().clone(), dir.clone(), [5u8; 32], "Desk".into(), l2).unwrap();
        assert!(desk.is_linked());
        assert_eq!(desk.me().identity, phone_id.public_key().to_hex());
        assert_eq!(desk.me().kick_id, 7);
        assert_eq!(desk.inner.device.public_key(), o.device, "the device key the phone listed");
        assert!(matches!(desk.export_identity("pw"), Err(MessengerError::NotHolder)));
        assert!(matches!(desk.link_device(&offer), Err(MessengerError::NotHolder)));
        assert!(desk.contact(&peer).unwrap().kick_verified);
        desk.inner.on_wrap(proto::seal_link_grant(&phone_dev, &to, &o.secret, &second).unwrap());
        let got = desk.messages(&peer, None, 10);
        assert_eq!(got.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(), ["selam", "naber"]);
        // Written to there: let in here too (no request).
        assert!(desk.inner.state.lock().unwrap().may_write(&peer));
        assert!(desk.inner.state.lock().unwrap().link.is_none(), "every part came");
        // The phone's directory is the device list; no directory is signed here.
        assert!(desk.inner.directory.lock().unwrap().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bio_proof_and_presence() {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let open_s = |name: &str| {
            let dir = std::env::temp_dir().join(format!("kcm-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let l = Arc::new(Seen::default());
            (Messenger::open(rt.handle().clone(), dir, [4u8; 32], name.into(), l.clone()).unwrap(), l)
        };
        let (ali, ali_l) = open_s("ali-bio");
        let (berk, _) = open_s("berk-bio");
        ali.set_kick_account(1, "ali".into());
        berk.set_kick_account(2, "berk".into());
        let ali_dir = ali.inner.directory.lock().unwrap().clone().unwrap();
        let berk_dir = berk.inner.directory.lock().unwrap().clone().unwrap();
        let ali_id = berk.inner.apply_profile(&proto::parse_directory(&ali_dir).unwrap(), false).identity;
        let berk_id = ali.inner.apply_profile(&proto::parse_directory(&berk_dir).unwrap(), false).identity;

        // Berk's bio: Ali sees the account is his.
        let code = berk.my_kick_code().unwrap();
        assert!(!ali.check_kick_bio(&berk_id, "just a streamer"));
        assert!(!ali.contact(&berk_id).unwrap().kick_verified);
        assert!(ali.check_kick_bio(&berk_id, &format!("just a streamer {code}")));
        assert!(ali.contact(&berk_id).unwrap().kick_verified);
        // Someone else's code proves nothing.
        let ali_code = ali.my_kick_code().unwrap();
        assert!(!berk.check_kick_bio(&ali_id, &code));
        assert!(berk.check_kick_bio(&ali_id, &ali_code));

        // Presence: Berk comes on screen; the ephemeral wrap reaches Ali (who let him in: a Kick
        // proof alone keeps a stranger a request).
        ali.accept_request(&berk_id);
        berk.send(&ali_id, "selam", None).unwrap();
        berk.inner.outbox.lock().unwrap().clear();
        let to_ali = |p: proto::Control| {
            let wraps = proto::seal_presence(&berk.inner.device, &berk.inner.identity_pk, &PublicKey::from_hex(&ali_id).unwrap(), &p, &[ali.inner.device.public_key().into()]).unwrap();
            ali.inner.on_relay_event(RelayEvent::Event { relay: 0, sub: SUB_PRESENCE.into(), event: Box::new(wraps[0].1.clone()) });
        };
        to_ali(proto::Control::Presence { online: true, seen: 0, ask: true });
        assert!(ali.presence(&berk_id).online);
        assert!(ali.presence(&berk_id).last_seen > 0);
        assert_eq!(ali_l.0.lock().unwrap().last().unwrap(), &format!("{berk_id}:true"));
        // Berk asked: he watches Ali now.
        assert!(ali.inner.watchers.lock().unwrap().contains_key(&berk_id));
        // He leaves: offline, last seen kept from when he left.
        to_ali(proto::Control::Presence { online: false, seen: 1_000, ask: false });
        assert!(!ali.presence(&berk_id).online);
        assert!(ali.presence(&berk_id).last_seen > 1_000);
        // Receipts: Berk's message is delivered to Ali, then read.
        let hand = |from: &Messenger, to: &Messenger| {
            let wraps: Vec<Event> = from.inner.outbox.lock().unwrap().drain().map(|(_, (_, _, w))| w).collect();
            for w in wraps {
                to.inner.on_relay_event(RelayEvent::Event { relay: 0, sub: SUB_INBOX.into(), event: Box::new(w) });
            }
        };
        let sent = berk.send(&ali_id, "nasılsın", None).unwrap();
        hand(&berk, &ali);
        assert_eq!(ali.unread_total(), 1);
        std::thread::sleep(Duration::from_millis(1800));
        hand(&ali, &berk);
        assert_eq!(berk.messages(&ali_id, None, 5).last().unwrap().status, MsgStatus::Delivered);
        ali.mark_read(&berk_id);
        hand(&ali, &berk);
        assert_eq!(berk.messages(&ali_id, None, 5).last().unwrap().id, sent.id);
        assert_eq!(berk.messages(&ali_id, None, 5).last().unwrap().status, MsgStatus::Read);
        // Off: none shown.
        ali.set_share_presence(false);
        assert!(!ali.presence(&berk_id).online);
        ali.reset();
        berk.reset();
    }
}

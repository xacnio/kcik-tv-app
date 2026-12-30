//! The running messenger: the keys and conversations (store), the relays (pool), and what
//! happens between them. The apps hold one [`Messenger`] and hear from it through a
//! [`MessengerListener`] (on the runtime's threads; a UI moves to its own thread).

use crate::proto::{self, Device, Directory, Profile};
use crate::relay::{BACKUP_RELAYS, DEFAULT_RELAYS, FIRST_RELAYS, MAX_PEER_RELAYS, Pool, RelayEvent, RelayState};
use crate::store::{Contact, MsgStatus, STRANGERS_CAP, State, Store};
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
/// Wrong message keys from everyone together in an hour: past this, strangers' keys aren't even tried
/// (new identities each get [`KEY_STRIKES`], so only a global limit stops guessing the 4 digits).
const KEY_FAILURES_PER_HOUR: usize = 20;
/// "Wrong key" answers sent in an hour at most (the rest are dropped silently).
const KEY_REPLIES_PER_HOUR: usize = 10;
/// Relay lookups for strangers' directories in an hour at most.
const STRANGER_LOOKUPS_PER_HOUR: usize = 60;
/// How far ahead of this clock a message's time may show.
const AT_SKEW: u64 = 300;
const REQUEST_MESSAGES: usize = 20;
/// Ids in one receipt at most (the newest).
const RECEIPT_IDS: usize = 60;
/// A contact is told the push endpoint again after this long (a new device of theirs learns it).
const PUSH_RETELL: u64 = 7 * 24 * 3600;
/// One wake per endpoint this often at most (the woken device stays on the relays a while).
const WAKE_GAP: u64 = 20;
/// At most this many relays of the user's own.
pub const MAX_RELAYS: usize = 12;
/// The backups join after the user's relays were this long mostly down (seconds) …
const BACKUP_AFTER: u64 = 120;
/// … and leave after they were up again this long.
const BACKUP_UNTIL: u64 = 600;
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
    #[error("this Kick account isn't proven yet (its bio doesn't carry the code)")]
    NotProven,
    #[error("their Kick account isn't proven (its bio doesn't carry their code)")]
    PeerNotProven,
}

/// Who a Kick account is on KCIKTV.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KickLookup {
    /// The identity whose code is in the account's bio.
    Found(ContactInfo),
    /// Someone claims the account, but the bio carries no claimant's code: nobody to write to.
    Unproven,
    /// Nobody claims it.
    Missing,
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
    /// Itself (for tasks started from a `&self` method).
    me: std::sync::Weak<Inner>,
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
    /// When strangers' message keys were wrong lately (all identities together).
    key_failures: Mutex<std::collections::VecDeque<u64>>,
    /// When "wrong key" answers went out lately.
    key_replies: Mutex<std::collections::VecDeque<u64>>,
    /// When strangers' directories were looked up lately.
    lookups: Mutex<std::collections::VecDeque<u64>>,
}

/// Times in the last hour kept in `q` (older ones dropped): how many.
fn recent(q: &mut std::collections::VecDeque<u64>, now: u64) -> usize {
    while q.front().map(|t| now.saturating_sub(*t) > 3600).unwrap_or(false) {
        q.pop_front();
    }
    q.len()
}

/// One more in the hour when there is room for it.
fn take_slot(q: &Mutex<std::collections::VecDeque<u64>>, limit: usize) -> bool {
    let now = Timestamp::now().as_secs();
    let mut q = q.lock().unwrap();
    if recent(&mut q, now) >= limit {
        return false;
    }
    q.push_back(now);
    true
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
        // A time pushed ahead by a forged wrap (before it was checked) would skip every real one.
        state.inbox_since = state.inbox_since.min(Timestamp::now().as_secs() + proto::MAX_SKEW);
        let (identity, identity_pk) = if state.identity_sk.is_empty() && !state.identity_pk.is_empty() {
            (None, PublicKey::from_hex(&state.identity_pk).map_err(|_| MessengerError::InvalidKey)?)
        } else {
            let k = Keys::parse(&state.identity_sk).map_err(|_| MessengerError::InvalidKey)?;
            let pk = k.public_key();
            (Some(k), pk)
        };
        let device = Keys::parse(&state.device_sk).map_err(|_| MessengerError::InvalidKey)?;
        store.save(&state)?;
        let inner = Arc::new_cyclic(|me| Inner {
            me: me.clone(),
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
            key_failures: Mutex::new(std::collections::VecDeque::new()),
            key_replies: Mutex::new(std::collections::VecDeque::new()),
            lookups: Mutex::new(std::collections::VecDeque::new()),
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
            if s.kick_id != kick_id {
                // Another account: its bio has to carry its own code.
                s.own_proven_at = 0;
            }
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
        let (pool, mut events) = Pool::start(&self.inner.handle, urls, BACKUP_RELAYS);
        let pool = Arc::new(pool);
        *self.inner.pool.lock().unwrap() = Some(pool.clone());
        self.inner.watch_relays(&pool);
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
            this.refill_strangers().await;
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

    /// Other relays: wss:// (or ws:// for a relay of one's own), at most [`MAX_RELAYS`]. The pool
    /// starts again on them and the directory names them. False (nothing changed) for an empty or
    /// unchanged list.
    pub fn set_relays(&self, relays: Vec<String>) -> bool {
        let mut clean: Vec<String> = Vec::new();
        for r in relays {
            let r = r.trim().trim_end_matches('/').to_string();
            if proto::relay_url_ok(&r, true) && !clean.iter().any(|x| x.eq_ignore_ascii_case(&r)) {
                clean.push(r);
            }
        }
        clean.truncate(MAX_RELAYS);
        if clean.is_empty() {
            return false;
        }
        {
            let mut s = self.inner.state.lock().unwrap();
            if s.relays == clean {
                return false;
            }
            s.relays = clean;
            // Signed again with the new list.
            s.directory_published = 0;
        }
        *self.inner.directory.lock().unwrap() = None;
        self.inner.dirty.store(true, Ordering::Relaxed);
        self.inner.save_if_dirty();
        if self.inner.running.load(Ordering::SeqCst) {
            self.inner.running.store(false, Ordering::SeqCst);
            self.inner.pool.lock().unwrap().take();
            self.start();
        } else {
            self.inner.publish_directory_if_due();
        }
        true
    }

    /// Back to [`DEFAULT_RELAYS`].
    pub fn reset_relays(&self) -> bool {
        self.set_relays(DEFAULT_RELAYS.iter().map(|s| s.to_string()).collect())
    }

    /// The relays in use and whether each is connected: the user's, then the backups while they are on.
    pub fn relay_status(&self) -> Vec<RelayState> {
        match self.inner.pool() {
            Some(pool) => pool.status(),
            None => self.relays().into_iter().map(|url| RelayState { url, up: false, backup: false }).collect(),
        }
    }

    /// Other identities claiming a Kick account on the relays (newest first), proven or not: turning
    /// encrypted messages on asks whether the user's own account has a key elsewhere. Nothing is kept.
    pub async fn kick_claims(&self, kick_id: i64) -> Vec<String> {
        let events = self.inner.query(vec![proto::directory_filter_by_kick(kick_id)], Duration::from_secs(6)).await;
        let mut newest: HashMap<PublicKey, u64> = HashMap::new();
        for p in events.iter().filter_map(proto::parse_directory) {
            if p.directory.kick_id == kick_id && p.identity != self.inner.identity_pk {
                let at = newest.entry(p.identity).or_default();
                *at = (*at).max(p.created_at);
            }
        }
        let mut out: Vec<(PublicKey, u64)> = newest.into_iter().collect();
        out.sort_by_key(|(_, at)| std::cmp::Reverse(*at));
        out.into_iter().map(|(pk, _)| pk.to_hex()).collect()
    }

    /// The KCIKTV user behind a Kick account, looked up on the relays: only the identity whose code
    /// is in the account's bio (`bio`, as Kick shows it now). Claims nobody proved are no one: anyone
    /// can sign a claim, so writing to one could reach someone else.
    pub async fn find_kick_user(&self, kick_id: i64, bio: Option<String>) -> KickLookup {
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
            return KickLookup::Missing;
        }
        let Some(chosen) = bio.as_deref().and_then(|bio| newest.values().find(|p| proto::bio_has_code(bio, &proto::bio_code(&p.identity, kick_id))).cloned()) else {
            return KickLookup::Unproven;
        };
        let pinned = self.inner.state.lock().unwrap().kick_pins.get(&kick_id).cloned();
        let changed = pinned.as_ref().map(|pin| pin != &chosen.identity.to_hex()).unwrap_or(false);
        // The user looked them up: trusted first for the account.
        let info = self.inner.apply_profile(&chosen, changed, true);
        let info = self.inner.mark_kick_verified(&info.identity).unwrap_or(info);
        self.inner.release(&info.identity);
        self.inner.subscribe_contacts();
        KickLookup::Found(info)
    }

    /// The code this user puts in their Kick bio (none before the Kick account is known).
    pub fn my_kick_code(&self) -> Option<String> {
        let kick_id = self.inner.state.lock().unwrap().kick_id;
        (kick_id > 0).then(|| proto::bio_code(&self.inner.identity_pk, kick_id))
    }

    /// A contact's Kick bio, as Kick shows it now: proven when it carries their code, unproven when
    /// it doesn't (the code has to stay there). Messages held from them come in once proven.
    pub fn check_kick_bio(&self, peer: &str, bio: &str) -> bool {
        let Ok(pk) = PublicKey::from_hex(peer) else { return false };
        let (kick_id, was) = match self.inner.state.lock().unwrap().contact_or_stranger(peer) {
            Some(c) if c.kick_id > 0 => (c.kick_id, c.kick_verified),
            _ => return false,
        };
        if !proto::bio_has_code(bio, &proto::bio_code(&pk, kick_id)) {
            if was {
                let info = {
                    let mut s = self.inner.state.lock().unwrap();
                    s.contact_or_stranger_mut(peer).map(|c| {
                        c.kick_verified = false;
                        contact_info(peer, c)
                    })
                };
                self.inner.dirty.store(true, Ordering::Relaxed);
                if let Some(info) = info {
                    self.inner.listener.on_contact(info);
                }
            }
            return false;
        }
        if let Some(info) = self.inner.mark_kick_verified(peer) {
            self.inner.listener.on_contact(info.clone());
            self.inner.release(peer);
            // A stranger's held messages are a request now that they are proven: shown (and told once).
            let request = {
                let s = self.inner.state.lock().unwrap();
                !was && !s.knows(peer) && s.requests.get(peer).is_some_and(|l| !l.is_empty())
            };
            if request {
                self.inner.listener.on_request(info);
            }
        }
        true
    }

    /// Whether this user's own Kick bio carried their code when last read.
    pub fn own_proven(&self) -> bool {
        self.inner.state.lock().unwrap().own_proven()
    }

    /// This user's own Kick bio, as Kick shows it now: without the code nothing is sent or let in.
    /// Proven, what was held from proven contacts comes in.
    pub fn check_own_bio(&self, bio: &str) -> bool {
        let Some(code) = self.my_kick_code() else { return false };
        let proven = proto::bio_has_code(bio, &code);
        let held: Vec<String> = {
            let mut s = self.inner.state.lock().unwrap();
            let was = s.own_proven();
            s.own_proven_at = if proven { Timestamp::now().as_secs() } else { 0 };
            if proven && !was { s.requests.keys().cloned().collect() } else { Vec::new() }
        };
        self.inner.dirty.store(true, Ordering::Relaxed);
        for peer in held {
            self.inner.release(&peer);
        }
        proven
    }

    /// Messages held from people not proven yet, newest request first.
    pub fn requests(&self) -> Vec<RequestInfo> {
        let s = self.inner.state.lock().unwrap();
        let mut out: Vec<RequestInfo> = s
            .requests
            .iter()
            // Held from the unproven (or a contact whose proof is being read again): not shown.
            .filter(|(peer, m)| !m.is_empty() && !s.knows(peer) && s.contact_or_stranger(peer).is_some_and(|c| c.kick_verified))
            .map(|(peer, m)| RequestInfo {
                // A stranger's profile lives in memory only: until it is looked up again, the identity alone.
                contact: s.contact_or_stranger(peer).map(|c| contact_info(peer, c)).unwrap_or_else(|| contact_info(peer, &Contact::default())),
                messages: m.clone(),
            })
            .collect();
        out.sort_by_key(|r| std::cmp::Reverse(r.messages.last().map(|m| m.at).unwrap_or(0)));
        out
    }

    /// Lets someone's messages in (now and from now on).
    pub fn accept_request(&self, peer: &str) {
        let kept = {
            let mut s = self.inner.state.lock().unwrap();
            let kept = s.keep_stranger(peer);
            if let Some(c) = s.contacts.get_mut(peer) {
                c.accepted = true;
            }
            if kept {
                pin_if_free(&mut s, peer);
            }
            kept
        };
        self.inner.dirty.store(true, Ordering::Relaxed);
        if !kept {
            // Their profile was only in memory (gone with a restart): looked up again.
            self.inner.accept_unknown(peer);
            return;
        }
        self.inner.subscribe_contacts();
        self.inner.release(peer);
        self.inner.tell_push_if_due(peer);
    }

    /// Drops someone's held messages (they can write again: another request).
    pub fn delete_request(&self, peer: &str) {
        let mut s = self.inner.state.lock().unwrap();
        if let Some(list) = s.requests.remove(peer) {
            s.tombstone(list.iter().map(|m| m.id.as_str()));
        }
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
                // Strangers' go; contacts' wait for their proof.
                let strangers: Vec<String> = s.requests.keys().filter(|p| !s.knows(p)).cloned().collect();
                for p in strangers {
                    s.requests.remove(&p);
                }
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
        // Both accounts proven by their Kick bios, or nothing goes.
        {
            let s = self.inner.state.lock().unwrap();
            if !s.own_proven() {
                return Err(MessengerError::NotProven);
            }
            if !s.contact_or_stranger(peer).is_some_and(|c| c.kick_verified) {
                return Err(MessengerError::PeerNotProven);
            }
        }
        // Writing to them lets their answers in.
        let (held, was_stranger) = {
            let mut s = self.inner.state.lock().unwrap();
            let was_stranger = !s.contacts.contains_key(peer) && s.keep_stranger(peer);
            pin_if_free(&mut s, peer);
            let held = match s.contacts.get_mut(peer) {
                Some(c) if !c.accepted => {
                    c.accepted = true;
                    true
                }
                _ => false,
            };
            (held, was_stranger)
        };
        if was_stranger {
            self.inner.subscribe_contacts();
        }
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
        self.inner.also_to_peer(peer, &out.wraps);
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
        s.contact_or_stranger(peer).map(|c| contact_info(peer, c))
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
        let gone: Vec<String> = s.conversations.get_mut(peer).map(|l| l.drain(..).map(|m| m.id).collect()).unwrap_or_default();
        s.tombstone(gone.iter().map(String::as_str));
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
            s.tombstone([id]);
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
        let gone: Vec<String> = s.conversations.remove(peer).unwrap_or_default().into_iter().chain(s.requests.remove(peer).unwrap_or_default()).map(|m| m.id).collect();
        s.tombstone(gone.iter().map(String::as_str));
        s.unread.remove(peer);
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
        let (info, was_stranger) = {
            let mut s = self.inner.state.lock().unwrap();
            let was_stranger = verified && !s.contacts.contains_key(peer) && s.keep_stranger(peer);
            let Some(c) = s.contacts.get_mut(peer) else { return };
            c.verified = verified;
            if verified {
                c.key_changed = false;
                let kid = c.kick_id;
                if kid > 0 {
                    s.kick_pins.insert(kid, peer.to_string());
                }
            }
            (s.contacts.get(peer).map(|c| contact_info(peer, c)), was_stranger)
        };
        self.inner.dirty.store(true, Ordering::Relaxed);
        if let Some(i) = info {
            self.inner.listener.on_contact(i);
        }
        if was_stranger {
            self.inner.subscribe_contacts();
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
    let Some(c) = s.contact_or_stranger(peer) else { return Vec::new() };
    c.devices.iter().filter_map(|d| Some(proto::To { pk: PublicKey::from_hex(d).ok()?, kem: c.kems.get(d).cloned() })).collect()
}

/// A contact's fields from their directory (when it is not older than the one held). `flag`: another
/// identity is trusted for the account, so this one is marked changed and unproven.
fn fill_contact(c: &mut Contact, p: &Profile, flag: bool) {
    if p.created_at >= c.directory_at {
        // Another Kick account or name under the same key: the bio proof was for what it said before.
        let moved = c.kick_id != 0 && (c.kick_id != p.directory.kick_id || !c.kick_name.eq_ignore_ascii_case(&p.directory.kick_name));
        if moved {
            if c.kick_verified {
                c.key_changed = true;
            }
            c.kick_verified = false;
        }
        c.kick_id = p.directory.kick_id;
        c.kick_name = p.directory.kick_name.clone();
        c.devices = p.directory.devices.iter().map(|d| d.pk.clone()).collect();
        c.kems = p.directory.devices.iter().filter_map(|d| d.kem.clone().map(|k| (d.pk.clone(), k))).collect();
        c.directory_at = p.created_at;
        c.key_required = p.directory.key;
        c.relays = p.directory.relays.clone();
    }
    if flag {
        c.key_changed = true;
        c.verified = false;
        c.kick_verified = false;
    }
}

/// A contact the user chose (wrote to, let in) is trusted for their Kick account, unless someone is already.
fn pin_if_free(s: &mut State, peer: &str) {
    let Some(kid) = s.contacts.get(peer).map(|c| c.kick_id).filter(|k| *k > 0) else { return };
    s.kick_pins.entry(kid).or_insert_with(|| peer.to_string());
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
        if c.kick_verified && !x.kick_verified {
            // Read on the device that sent it: as fresh as this grant.
            x.kick_verified_at = Timestamp::now().as_secs();
        }
        x.kick_verified |= c.kick_verified;
        // Someone talked to there is let in here too.
        x.accepted |= talked;
        // Pinned only for someone the user chose there (not a stranger who merely wrote).
        if c.kick_id > 0 && (c.verified || c.kick_verified || talked) {
            s.kick_pins.entry(c.kick_id).or_insert_with(|| c.identity.clone());
        }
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

    /// Turns the backups on after the user's relays were mostly down a while, off once they are
    /// back. Ends with the pool.
    fn watch_relays(self: &Arc<Self>, pool: &Arc<Pool>) {
        let (inner, pool) = (Arc::downgrade(self), Arc::downgrade(pool));
        self.handle.spawn(async move {
            let (mut low_since, mut fine_since): (Option<u64>, Option<u64>) = (None, None);
            loop {
                tokio::time::sleep(Duration::from_secs(15)).await;
                let (Some(inner), Some(pool)) = (inner.upgrade(), pool.upgrade()) else { return };
                let now = Timestamp::now().as_secs();
                let need = pool.own_urls().len().min(2);
                if pool.own_connected() < need {
                    fine_since = None;
                    let since = *low_since.get_or_insert(now);
                    if !pool.backups_on() && now.saturating_sub(since) >= BACKUP_AFTER {
                        log::info!("messenger: own relays down, backups on");
                        pool.set_backups(true);
                        inner.listener.on_relays(pool.connected() as u32, pool.active() as u32);
                    }
                } else {
                    low_since = None;
                    let since = *fine_since.get_or_insert(now);
                    if pool.backups_on() && now.saturating_sub(since) >= BACKUP_UNTIL {
                        log::info!("messenger: own relays back, backups off");
                        pool.set_backups(false);
                        inner.listener.on_relays(pool.connected() as u32, pool.active() as u32);
                    }
                }
            }
        });
    }

    /// Wraps for a contact's devices also left on the relays their directory names that the pool
    /// does not have (one connection each, closed after). A relay there taking a wrap counts as sent.
    fn also_to_peer(&self, peer: &str, wraps: &[(PublicKey, Event)]) {
        let Some(pool) = self.pool() else { return };
        let (devices, relays) = {
            let s = self.state.lock().unwrap();
            let Some(c) = s.contacts.get(peer) else { return };
            (c.devices.clone(), c.relays.clone())
        };
        let mine: Vec<String> = pool.status().into_iter().map(|r| r.url.trim_end_matches('/').to_ascii_lowercase()).collect();
        let extra: Vec<String> = relays
            .into_iter()
            .filter(|r| proto::relay_url_ok(r, false) && !mine.contains(&r.trim_end_matches('/').to_ascii_lowercase()))
            .take(MAX_PEER_RELAYS)
            .collect();
        let theirs: Vec<Event> = wraps.iter().filter(|(to, _)| devices.contains(&to.to_hex())).map(|(_, w)| w.clone()).collect();
        if extra.is_empty() || theirs.is_empty() {
            return;
        }
        for url in extra {
            let (weak, theirs) = (self.me.clone(), theirs.clone());
            self.handle.spawn(async move {
                let taken = crate::relay::publish_once(&url, &theirs, Duration::from_secs(6)).await;
                let Some(inner) = weak.upgrade() else { return };
                for id in taken {
                    inner.on_relay_event(RelayEvent::Ok { relay: usize::MAX, id, accepted: true, message: String::new() });
                }
            });
        }
    }

    fn publish_directory_if_due(&self) {
        let (dir, due) = {
            let s = self.state.lock().unwrap();
            if s.kick_id <= 0 {
                return;
            }
            let now = Timestamp::now().as_secs();
            let due = now.saturating_sub(s.directory_published) > REPUBLISH_AFTER;
            (Directory::new(s.kick_id, s.kick_name.clone(), s.devices.clone()).with_key(s.write_key.is_some()).with_relays(&s.relays), due)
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
                        drop(s);
                        // Found by everyone: also on the default relays the user left out.
                        let missing: Vec<String> = DEFAULT_RELAYS
                            .iter()
                            .filter(|d| !pool.urls().iter().any(|u| u.trim_end_matches('/').eq_ignore_ascii_case(d)))
                            .map(|d| d.to_string())
                            .collect();
                        for url in missing {
                            let ev = ev.clone();
                            self.handle.spawn(async move {
                                crate::relay::publish_once(&url, &[ev], Duration::from_secs(6)).await;
                            });
                        }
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
                    self.listener.on_relays(pool.connected() as u32, pool.active() as u32);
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
                            let info = self.apply_profile(&p, false, false);
                            self.listener.on_contact(info);
                        }
                    }
                } else if let Some(q) = self.queries.lock().unwrap().get_mut(&sub) {
                    // Checked before the id dedupes: junk under a real event's id can't push it out.
                    if !q.events.iter().any(|e| e.id == event.id) && event.verify().is_ok() {
                        q.events.push(*event);
                    }
                }
            }
            RelayEvent::Eose { relay, sub } => {
                let total = self.pool().map(|p| p.active()).unwrap_or(0);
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

    /// A directory taken in: the contact's devices and name (a stranger held in memory becomes a
    /// kept contact). `pin`: the user chose them (looked them up, let them in), so they are trusted
    /// for their Kick account when no one is yet.
    fn apply_profile(&self, p: &Profile, changed: bool, pin: bool) -> ContactInfo {
        let key = p.identity.to_hex();
        let mut s = self.state.lock().unwrap();
        let pinned_other = s.kick_pins.get(&p.directory.kick_id).map(|pin| pin != &key).unwrap_or(false);
        if pin && !s.kick_pins.contains_key(&p.directory.kick_id) {
            s.kick_pins.insert(p.directory.kick_id, key.clone());
        }
        if !s.contacts.contains_key(&key) {
            // What was held of them as a stranger (strikes, a bio proof) comes along.
            let c = s.strangers.remove(&key).unwrap_or_default();
            s.contacts.insert(key.clone(), c);
        }
        let c = s.contacts.get_mut(&key).expect("just inserted");
        fill_contact(c, p, changed || pinned_other);
        let info = contact_info(&key, c);
        drop(s);
        self.dirty.store(true, Ordering::Relaxed);
        info
    }

    /// The directory of someone who wrote: a contact's is taken in; a stranger's is held in memory
    /// only (no pin, no subscription, nothing written). Whether they are a contact.
    fn apply_sender(&self, p: &Profile) -> (ContactInfo, bool) {
        let key = p.identity.to_hex();
        let mut s = self.state.lock().unwrap();
        if s.contacts.contains_key(&key) {
            drop(s);
            return (self.apply_profile(p, false, false), true);
        }
        let pinned_other = s.kick_pins.get(&p.directory.kick_id).map(|pin| pin != &key).unwrap_or(false);
        let c = s.strangers.entry(&key);
        fill_contact(c, p, pinned_other);
        (contact_info(&key, c), false)
    }

    /// The inbox is asked from here next time: only a wrap that opened and passed the checks moves
    /// it, and never past this clock (a forged far-future time would skip every real wrap after).
    fn advance_inbox(&self, at: u64) {
        let at = at.min(Timestamp::now().as_secs() + proto::MAX_SKEW);
        let mut s = self.state.lock().unwrap();
        if at > s.inbox_since {
            s.inbox_since = at;
            self.dirty.store(true, Ordering::Relaxed);
        }
    }

    fn on_wrap(self: &Arc<Self>, wrap: Event) {
        // Checked before it counts as seen: junk under a real wrap's id can't shadow the real one.
        if wrap.verify().is_err() {
            return;
        }
        if !self.state.lock().unwrap().mark_seen(&wrap.id.to_hex()) {
            return;
        }
        self.dirty.store(true, Ordering::Relaxed);
        let at = wrap.created_at.as_secs();
        let kems = self.state.lock().unwrap().kem_keys.clone();
        let (sender, rumor) = match proto::unwrap(&self.device, &kems, &wrap) {
            Ok(x) => x,
            Err(e) => {
                log::debug!("messenger: a wrap didn't open: {e}");
                return;
            }
        };
        // A wrap meant to expire: a rumor older than relays keep its kind is a replay. (Not the wrap's own
        // expiration: wraps are back-dated up to two days, so a link grant's may have passed already.)
        if wrap.tags.expiration().is_some() {
            let keep = if rumor.kind == Kind::Custom(proto::KIND_LINK) {
                proto::EXPIRE_LINK
            } else if rumor.kind == Kind::Custom(proto::KIND_CONTROL) {
                proto::EXPIRE_CONTROL
            } else {
                proto::EXPIRE_MESSAGE
            };
            if rumor.created_at.as_secs().saturating_add(keep) < Timestamp::now().as_secs() {
                return;
            }
        }
        if rumor.kind == Kind::Custom(proto::KIND_LINK) {
            return self.on_link_grant(sender, rumor, at);
        }
        if rumor.kind == Kind::Custom(proto::KIND_CONTROL) {
            if let Ok(c) = proto::control_from_rumor(sender, rumor) {
                let taken = match c.control {
                    proto::Control::DeviceKem { .. } => self.on_device_kem(c),
                    proto::Control::Push { .. } => self.on_push(c),
                    proto::Control::Privacy { .. } => self.on_privacy(c),
                    proto::Control::KeyRejected { .. } => self.on_key_rejected(c),
                    _ => self.on_receipt(c),
                };
                if taken {
                    self.advance_inbox(at);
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
            self.advance_inbox(at);
            let peer = msg.to.to_hex();
            if self.state.lock().unwrap().contacts.contains_key(&peer) {
                self.deliver(&peer, &msg, true);
                return;
            }
            // Started on my other device: who they are comes from their directory (the user chose them).
            let this = self.clone();
            self.handle.spawn(async move {
                let events = this.query(vec![proto::directory_filter_by_identity([msg.to])], Duration::from_secs(6)).await;
                let best = events.iter().filter_map(proto::parse_directory).filter(|p| p.identity == msg.to).max_by_key(|p| p.created_at);
                if let Some(p) = best {
                    let info = this.apply_profile(&p, false, true);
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
        let device = msg.sender_device.to_hex();
        let (known_device, contact) = {
            let s = self.state.lock().unwrap();
            (s.contact_or_stranger(&peer).map(|c| c.devices.contains(&device)).unwrap_or(false), s.contacts.contains_key(&peer))
        };
        if known_device {
            self.advance_inbox(at);
            self.deliver(&peer, &msg, false);
            return;
        }
        if !contact {
            // A stranger: no lookup for one who would be dropped anyway, and only so many an hour.
            {
                let s = self.state.lock().unwrap();
                if s.is_blocked(&peer) || s.policy() == WritePolicy::Nobody {
                    return;
                }
                if s.write_key.is_some() && recent(&mut self.key_failures.lock().unwrap(), Timestamp::now().as_secs()) >= KEY_FAILURES_PER_HOUR {
                    return;
                }
            }
            if !take_slot(&self.lookups, STRANGER_LOOKUPS_PER_HOUR) {
                return;
            }
        }
        // A new contact or a new device of theirs: their directory decides.
        let this = self.clone();
        self.handle.spawn(async move {
            let events = this.query(vec![proto::directory_filter_by_identity([msg.sender_identity])], Duration::from_secs(6)).await;
            let best = events.iter().filter_map(proto::parse_directory).filter(|p| p.identity == msg.sender_identity).max_by_key(|p| p.created_at);
            let Some(p) = best.filter(|p| p.directory.has_device(&msg.sender_device)) else {
                log::debug!("messenger: a message from a device not in its sender's directory was dropped");
                return;
            };
            // Not an older directory than the one held (a relay replaying one that still lists a removed device).
            let held_at = this.state.lock().unwrap().contact_or_stranger(&peer).map(|c| c.directory_at).unwrap_or(0);
            if p.created_at < held_at {
                log::debug!("messenger: a message vouched for by an outdated directory was dropped");
                return;
            }
            let (info, contact) = this.apply_sender(&p);
            if contact {
                this.listener.on_contact(info);
                this.subscribe_contacts();
            }
            this.advance_inbox(at);
            this.deliver(&peer, &msg, false);
        });
    }

    /// A request let in whose profile was only in memory (gone with a restart): their directory is
    /// looked up again, then they are a contact.
    fn accept_unknown(self: &Arc<Self>, peer: &str) {
        let Ok(pk) = PublicKey::from_hex(peer) else { return };
        if !self.state.lock().unwrap().requests.contains_key(peer) {
            return;
        }
        let this = self.clone();
        let peer = peer.to_string();
        self.handle.spawn(async move {
            let events = this.query(vec![proto::directory_filter_by_identity([pk])], Duration::from_secs(6)).await;
            let Some(p) = events.iter().filter_map(proto::parse_directory).filter(|p| p.identity == pk).max_by_key(|p| p.created_at) else { return };
            this.apply_profile(&p, false, true);
            let info = {
                let mut s = this.state.lock().unwrap();
                let Some(c) = s.contacts.get_mut(&peer) else { return };
                c.accepted = true;
                contact_info(&peer, c)
            };
            this.dirty.store(true, Ordering::Relaxed);
            this.listener.on_contact(info);
            this.subscribe_contacts();
            this.release(&peer);
            this.tell_push_if_due(&peer);
        });
    }

    /// Held requests whose senders' profiles were only in memory: looked up again (for display).
    async fn refill_strangers(self: &Arc<Self>) {
        let missing: Vec<PublicKey> = {
            let s = self.state.lock().unwrap();
            s.requests.keys().filter(|p| s.contact_or_stranger(p).is_none()).filter_map(|p| PublicKey::from_hex(p).ok()).take(STRANGERS_CAP).collect()
        };
        if missing.is_empty() {
            return;
        }
        let events = self.query(vec![proto::directory_filter_by_identity(missing.clone())], Duration::from_secs(6)).await;
        let mut best: HashMap<PublicKey, Profile> = HashMap::new();
        for p in events.iter().filter_map(proto::parse_directory) {
            if missing.contains(&p.identity) && best.get(&p.identity).is_none_or(|old| old.created_at < p.created_at) {
                best.insert(p.identity, p);
            }
        }
        for p in best.values() {
            let (info, _) = self.apply_sender(p);
            self.listener.on_contact(info);
        }
    }

    /// Someone proved their Kick account: marked, and pinned for it.
    fn mark_kick_verified(&self, peer: &str) -> Option<ContactInfo> {
        let info = {
            let mut s = self.state.lock().unwrap();
            let c = s.contact_or_stranger_mut(peer)?;
            c.kick_verified = true;
            c.kick_verified_at = Timestamp::now().as_secs();
            let kid = c.kick_id;
            let info = contact_info(peer, c);
            if kid > 0 {
                s.kick_pins.insert(kid, peer.to_string());
            }
            info
        };
        self.dirty.store(true, Ordering::Relaxed);
        Some(info)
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
        // Checked before it counts as seen: junk under a real wrap's id can't shadow the real one.
        if wrap.verify().is_err() {
            return;
        }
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
    fn on_link_grant(self: &Arc<Self>, sender: PublicKey, rumor: UnsignedEvent, at: u64) {
        let Some(secret) = self.state.lock().unwrap().link.as_ref().map(|l| l.secret.clone()) else { return };
        let g = match proto::link_grant_from_rumor(&rumor, &secret) {
            Ok(g) => g,
            Err(e) => {
                log::debug!("messenger: link grant: {e}");
                return;
            }
        };
        self.advance_inbox(at);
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
    fn on_key_rejected(&self, c: proto::IncomingControl) -> bool {
        let proto::Control::KeyRejected { id, left } = c.control else { return false };
        let peer = c.sender_identity.to_hex();
        let (info, failed) = {
            let mut s = self.state.lock().unwrap();
            let device = c.sender_device.to_hex();
            if !s.contacts.get(&peer).is_some_and(|x| x.devices.contains(&device)) {
                return false;
            }
            // An older answer replayed doesn't count tries again (the message still counts failed).
            let fresh = s.fresh_control(&device, "key_rejected", c.created_at);
            let Some(contact) = s.contacts.get_mut(&peer) else { return false };
            if fresh {
                // Tries only go down (the answers may come in any order); a new key starts again.
                let left = left.min(KEY_STRIKES);
                contact.key_rejected = Some(contact.key_rejected.map_or(left, |old| old.min(left)));
            }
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
        true
    }

    /// My other device changed who may write or my key: taken here when newer.
    fn on_privacy(self: &Arc<Self>, c: proto::IncomingControl) -> bool {
        let proto::Control::Privacy { policy, key, blocked, at } = c.control else { return false };
        if c.sender_identity != self.identity_pk {
            return false;
        }
        let Some(policy) = WritePolicy::parse(&policy) else { return false };
        let key = key.filter(|k| k.len() == 4 && k.bytes().all(|b| b.is_ascii_digit()));
        let key_changed = {
            let mut s = self.state.lock().unwrap();
            let device = c.sender_device.to_hex();
            if !s.devices.iter().any(|d| d.pk == device) {
                return false;
            }
            if at <= s.privacy_at {
                // From my device, only not newer: the wrap still counts as read.
                return true;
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
        true
    }

    /// A linked device of mine (one that can't sign the directory) sends its ML-KEM key: it goes in.
    fn on_device_kem(&self, c: proto::IncomingControl) -> bool {
        let proto::Control::DeviceKem { kem } = c.control else { return false };
        if c.sender_identity != self.identity_pk || kem.len() > proto::MAX_KEM_CHARS {
            return false;
        }
        let device = c.sender_device.to_hex();
        let changed = {
            let mut s = self.state.lock().unwrap();
            if !s.devices.iter().any(|d| d.pk == device) {
                return false;
            }
            // An older key replayed would replace the newer one.
            if !s.fresh_control(&device, "device_kem", c.created_at) {
                return true;
            }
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
        true
    }

    /// A contact's device tells where to wake it (or stops).
    fn on_push(&self, c: proto::IncomingControl) -> bool {
        let proto::Control::Push { url } = c.control else { return false };
        let me = self.identity_pk;
        if c.to != me || c.sender_identity == me {
            return false;
        }
        let (peer, device) = (c.sender_identity.to_hex(), c.sender_device.to_hex());
        {
            let mut s = self.state.lock().unwrap();
            if !s.contacts.get(&peer).is_some_and(|x| x.devices.contains(&device)) {
                return false;
            }
            // An older endpoint (or "stop") replayed would undo the newer one.
            if !s.fresh_control(&device, "push", c.created_at) {
                return true;
            }
            let Some(ct) = s.contacts.get_mut(&peer) else { return false };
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
        true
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
        // Checked again: one stored before the host rules came in may point inside the network.
        let Some(url) = self.state.lock().unwrap().contacts.get(peer).and_then(|c| c.push.get(&device).cloned()).filter(|u| proto::push_url_ok(u)) else { return };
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
        self.also_to_peer(peer, &wraps);
    }

    /// A receipt control: theirs moves my messages on; mine (from my other device) reads theirs here.
    fn on_receipt(self: &Arc<Self>, c: proto::IncomingControl) -> bool {
        let proto::Control::Receipt { read, ids } = c.control else { return false };
        let me = self.identity_pk;
        let device = c.sender_device.to_hex();
        if c.sender_identity == me {
            // Read on my other device.
            let peer = c.to.to_hex();
            let mut s = self.state.lock().unwrap();
            if !read || !s.devices.iter().any(|d| d.pk == device) {
                return false;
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
            return true;
        }
        if c.to != me {
            return false;
        }
        let peer = c.sender_identity.to_hex();
        let (known, hide) = {
            let s = self.state.lock().unwrap();
            (s.contacts.get(&peer).map(|x| x.devices.contains(&device)).unwrap_or(false), s.hide_read_receipts)
        };
        if !known {
            return false;
        }
        // Read receipts off here: theirs show as "delivered".
        let status = if read && !hide { MsgStatus::Read } else { MsgStatus::Delivered };
        for id in ids.iter().take(RECEIPT_IDS) {
            self.set_status(&peer, id, status);
        }
        true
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
        self.also_to_peer(peer, &wraps);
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
        take_slot(&self.new_requests, NEW_REQUESTS_PER_HOUR)
    }

    fn deliver(self: &Arc<Self>, peer: &str, m: &proto::Incoming, mine: bool) {
        // Blocked here: theirs are dropped (nothing told back).
        if !mine && self.state.lock().unwrap().is_blocked(peer) {
            return;
        }
        // Deleted here: a relay handing it over again doesn't bring it back.
        if self.state.lock().unwrap().is_deleted(&m.id) {
            return;
        }
        // A stranger, when I ask for a message key: theirs must match (else dropped; three wrong
        // ones and they are ignored for good).
        if !mine {
            let mut s = self.state.lock().unwrap();
            if !s.knows(peer) {
                if let Some(k) = s.write_key.clone() {
                    let strikes = s.contact_or_stranger(peer).map(|c| c.key_strikes).unwrap_or(KEY_STRIKES);
                    if strikes >= KEY_STRIKES {
                        return;
                    }
                    let now = Timestamp::now().as_secs();
                    // Too many wrong keys lately, from anyone: none is tried, right or wrong (a new
                    // identity per three guesses would get through the 4 digits otherwise).
                    if recent(&mut self.key_failures.lock().unwrap(), now) >= KEY_FAILURES_PER_HOUR {
                        return;
                    }
                    if m.key.as_deref() != Some(k.as_str()) {
                        self.key_failures.lock().unwrap().push_back(now);
                        let strikes = match s.contact_or_stranger_mut(peer) {
                            Some(c) => {
                                c.key_strikes = c.key_strikes.saturating_add(1);
                                c.key_strikes
                            }
                            None => KEY_STRIKES,
                        };
                        self.dirty.store(true, Ordering::Relaxed);
                        drop(s);
                        // They hear it was turned down (and how many tries are left); after the
                        // last one, nothing more (guessing gets them nowhere). Only so many answers
                        // an hour: past that, silence.
                        let left = KEY_STRIKES.saturating_sub(strikes);
                        if take_slot(&self.key_replies, KEY_REPLIES_PER_HOUR) {
                            self.send_peer_control(peer, proto::Control::KeyRejected { id: m.id.clone(), left });
                        }
                        return;
                    }
                }
            }
        }
        let msg = Message {
            id: m.id.clone(),
            mine,
            text: m.text.clone(),
            // Their clock, but never far ahead of ours (it would sort above everything to come).
            at: m.created_at.min(Timestamp::now().as_secs() + AT_SKEW),
            status: if mine { MsgStatus::Sent } else { MsgStatus::Received },
            reply_to: m.reply_to.clone(),
        };
        // Not proven yet: held as a request (no notification, no receipt; nothing told back).
        if !mine {
            let held = {
                let mut s = self.state.lock().unwrap();
                // A contact unproven (or not read lately): held until their bio is read again.
                let known = s.knows(peer);
                if s.may_write(peer) {
                    None
                } else if !known && s.policy() == WritePolicy::Nobody {
                    // Nobody new may reach me: dropped, not even a request.
                    Some(None)
                } else if !known && !s.requests.contains_key(peer) && !self.take_new_request() {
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
                        Some(s.contact_or_stranger(peer).map(|c| contact_info(peer, c)))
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
        let ali_seen = berk.inner.apply_profile(&proto::parse_directory(&ali_dir).unwrap(), false, true);
        let berk_seen = ali.inner.apply_profile(&proto::parse_directory(&berk_dir).unwrap(), false, true);
        assert_eq!(ali_seen.kick_name, "ali");
        prove(&ali, &berk);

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
        let ali_seen = berk.inner.apply_profile(&proto::parse_directory(&ali_dir).unwrap(), false, true);
        let berk_seen = ali.inner.apply_profile(&proto::parse_directory(&berk_dir).unwrap(), false, true);
        prove(&ali, &berk);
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
    fn own_relays_go_in_the_directory() {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let (ali, _) = open("relays-ali", &rt);
        ali.set_kick_account(1, "ali".into());
        assert_eq!(ali.relays().len(), DEFAULT_RELAYS.len());
        // Junk only: nothing changes.
        assert!(!ali.set_relays(vec!["https://x.org".into(), " ".into()]));
        assert!(ali.set_relays(vec!["wss://relay.mine.org/".into(), "wss://relay.mine.org".into(), "ws://127.0.0.1:7000".into()]));
        assert_eq!(ali.relays(), vec!["wss://relay.mine.org".to_string(), "ws://127.0.0.1:7000".to_string()]);
        assert!(!ali.set_relays(vec!["wss://relay.mine.org".into(), "ws://127.0.0.1:7000".into()]));
        // The directory names the public one only.
        let dir = ali.inner.directory.lock().unwrap().clone().unwrap();
        let p = proto::parse_directory(&dir).unwrap();
        assert_eq!(p.directory.relays, vec!["wss://relay.mine.org".to_string()]);
        // Not running: the list, all down.
        let st = ali.relay_status();
        assert_eq!(st.len(), 2);
        assert!(st.iter().all(|r| !r.up && !r.backup));
        assert!(ali.reset_relays());
        assert_eq!(ali.relays().len(), DEFAULT_RELAYS.len());
        // A contact's relays come from their directory.
        let (berk, _) = open("relays-berk", &rt);
        berk.set_kick_account(2, "berk".into());
        berk.set_relays(vec!["wss://berk.example.org".into()]);
        let bdir = proto::parse_directory(&berk.inner.directory.lock().unwrap().clone().unwrap()).unwrap();
        ali.inner.apply_profile(&bdir, false, true);
        let key = berk.inner.identity_pk.to_hex();
        assert_eq!(ali.inner.state.lock().unwrap().contacts[&key].relays, vec!["wss://berk.example.org".to_string()]);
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
        let ali_id = berk.inner.apply_profile(&proto::parse_directory(&ali_dir).unwrap(), false, true).identity;
        let berk_id = ali.inner.apply_profile(&proto::parse_directory(&berk_dir).unwrap(), false, true).identity;
        prove(&ali, &berk);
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
        let ali_for_cem = cem.inner.apply_profile(&proto::parse_directory(&ali_dir).unwrap(), false, true).identity;
        let cem_id = ali.inner.apply_profile(&proto::parse_directory(&cem_dir).unwrap(), false, true).identity;
        prove(&ali, &cem);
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
        // Written to there: let in here too (no request), once this account's bio is read here.
        assert!(!desk.inner.state.lock().unwrap().may_write(&peer));
        assert!(desk.check_own_bio(&desk.my_kick_code().unwrap()));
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
        let ali_id = berk.inner.apply_profile(&proto::parse_directory(&ali_dir).unwrap(), false, true).identity;
        let berk_id = ali.inner.apply_profile(&proto::parse_directory(&berk_dir).unwrap(), false, true).identity;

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
        // Berk's own bio isn't read yet: nothing goes out.
        assert!(matches!(berk.send(&ali_id, "selam", None), Err(MessengerError::NotProven)));
        assert!(!berk.check_own_bio("just a streamer"));
        assert!(berk.check_own_bio(&format!("just a streamer {code}")));
        assert!(ali.check_own_bio(&ali_code));
        // The code has to stay: taken out of Ali's bio, Berk can't write to him until it is back.
        assert!(!berk.check_kick_bio(&ali_id, "just ali"));
        assert!(!berk.contact(&ali_id).unwrap().kick_verified);
        assert!(matches!(berk.send(&ali_id, "selam", None), Err(MessengerError::PeerNotProven)));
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

    fn sign_dir(id: &Keys, dir: &Directory, at: u64) -> Event {
        EventBuilder::new(Kind::ApplicationSpecificData, serde_json::to_string(dir).unwrap())
            .tag(Tag::identifier(proto::DIRECTORY_D))
            .tag(Tag::parse(["i", &proto::kick_tag(dir.kick_id)]).unwrap())
            .tag(Tag::hashtag(proto::APP))
            .custom_created_at(Timestamp::from_secs(at))
            .finalize(id)
            .unwrap()
    }

    /// Two users who looked each other up (contacts on both sides, nothing let in yet).
    fn pair(a: &str, b: &str, rt: &tokio::runtime::Runtime) -> (Messenger, Messenger, String, String) {
        let (x, _) = open(a, rt);
        let (y, _) = open(b, rt);
        x.set_kick_account(1, a.replace('-', "_"));
        y.set_kick_account(2, b.replace('-', "_"));
        let x_dir = x.inner.directory.lock().unwrap().clone().unwrap();
        let y_dir = y.inner.directory.lock().unwrap().clone().unwrap();
        let x_id = y.inner.apply_profile(&proto::parse_directory(&x_dir).unwrap(), false, true).identity;
        let y_id = x.inner.apply_profile(&proto::parse_directory(&y_dir).unwrap(), false, true).identity;
        prove(&x, &y);
        (x, y, x_id, y_id)
    }

    /// What the apps read from Kick: both bios carry their codes, each proven to the other.
    fn prove(a: &Messenger, b: &Messenger) {
        for m in [a, b] {
            assert!(m.check_own_bio(&format!("bio {}", m.my_kick_code().unwrap())));
        }
        for (m, other) in [(a, b), (b, a)] {
            let id = other.me().identity;
            if m.contact(&id).is_some() {
                assert!(m.check_kick_bio(&id, &other.my_kick_code().unwrap()));
            }
        }
    }

    fn pass(from: &Messenger, to: &Messenger) {
        let out: Vec<Event> = from.inner.outbox.lock().unwrap().drain().map(|(_, (_, _, w))| w).collect();
        for w in out {
            to.inner.on_relay_event(RelayEvent::Event { relay: 0, sub: SUB_INBOX.into(), event: Box::new(w) });
        }
    }

    #[test]
    fn proofs_must_stay_in_the_bio() {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let (ali, berk, ali_id, berk_id) = pair("fresh-ali", "fresh-berk", &rt);
        ali.send(&berk_id, "selam", None).unwrap();
        pass(&ali, &berk);
        berk.send(&ali_id, "aleykümselam", None).unwrap();
        pass(&berk, &ali);
        assert_eq!(ali.messages(&berk_id, None, 10).len(), 2);

        // Berk's proof wasn't read in a day: what he writes waits (not a request: he is a contact).
        ali.inner.state.lock().unwrap().contacts.get_mut(&berk_id).unwrap().kick_verified_at = Timestamp::now().as_secs() - crate::store::PROOF_FRESH - 1;
        berk.send(&ali_id, "orda mısın", None).unwrap();
        pass(&berk, &ali);
        assert_eq!(ali.messages(&berk_id, None, 10).len(), 2);
        assert!(ali.requests().is_empty());
        // Read again, still there: it comes in.
        assert!(ali.check_kick_bio(&berk_id, &berk.my_kick_code().unwrap()));
        assert_eq!(ali.messages(&berk_id, None, 10).len(), 3);

        // Ali takes his own code out: nothing goes out, nothing comes in, until it is back.
        assert!(!ali.check_own_bio("no code"));
        assert!(matches!(ali.send(&berk_id, "x", None), Err(MessengerError::NotProven)));
        berk.send(&ali_id, "hala burda", None).unwrap();
        pass(&berk, &ali);
        assert_eq!(ali.messages(&berk_id, None, 10).len(), 3);
        assert!(ali.check_own_bio(&ali.my_kick_code().unwrap()));
        assert_eq!(ali.messages(&berk_id, None, 10).len(), 4);
        ali.reset();
        berk.reset();
    }

    #[test]
    fn forged_wraps_dont_move_the_inbox() {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let (ali, berk, ali_id, berk_id) = pair("inb-ali", "inb-berk", &rt);
        berk.accept_request(&ali_id);
        let to_berk = |ev: Event| berk.inner.on_relay_event(RelayEvent::Event { relay: 0, sub: SUB_INBOX.into(), event: Box::new(ev) });
        let now = Timestamp::now().as_secs();
        let before = berk.inner.state.lock().unwrap().inbox_since;
        // Signed junk dated a year ahead: it doesn't open, the inbox time stays.
        let junk = EventBuilder::new(Kind::GiftWrap, "junk")
            .tag(Tag::public_key(berk.inner.device.public_key()))
            .custom_created_at(Timestamp::from_secs(now + 365 * 86_400))
            .finalize(&Keys::generate())
            .unwrap();
        to_berk(junk);
        assert_eq!(berk.inner.state.lock().unwrap().inbox_since, before);
        // A copy of a real wrap with other content (its id, no valid signature) first: the real one still comes in.
        ali.send(&berk_id, "selam", None).unwrap();
        let wrap = ali.inner.outbox.lock().unwrap().drain().map(|(_, (_, _, w))| w).next().unwrap();
        let mut forged = wrap.clone();
        forged.content = "junk".into();
        forged.created_at = Timestamp::from_secs(now + 365 * 86_400);
        to_berk(forged);
        assert_eq!(berk.inner.state.lock().unwrap().inbox_since, before);
        to_berk(wrap.clone());
        assert_eq!(berk.messages(&ali_id, None, 5).len(), 1);
        assert_eq!(berk.inner.state.lock().unwrap().inbox_since, wrap.created_at.as_secs());
        // Never past the clock (plus skew), whoever sends it.
        berk.inner.advance_inbox(now + 365 * 86_400);
        assert!(berk.inner.state.lock().unwrap().inbox_since <= Timestamp::now().as_secs() + proto::MAX_SKEW);
        ali.reset();
        berk.reset();
    }

    #[test]
    fn strangers_are_not_pinned_or_kept() {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let (ali, _) = open("pin-ali", &rt);
        let (cem, _) = open("pin-cem", &rt);
        ali.set_kick_account(1, "ali".into());
        cem.set_kick_account(3, "cem".into());
        let ali_dir = ali.inner.directory.lock().unwrap().clone().unwrap();
        let cem_dir = cem.inner.directory.lock().unwrap().clone().unwrap();
        let cem_p = proto::parse_directory(&cem_dir).unwrap();
        let cem_id = cem_p.identity.to_hex();
        // Cem writes: his directory comes from the lookup the message made.
        let (_, contact) = ali.inner.apply_sender(&cem_p);
        assert!(!contact);
        let ali_for_cem = cem.inner.apply_profile(&proto::parse_directory(&ali_dir).unwrap(), false, true).identity;
        assert!(cem.check_own_bio(&cem.my_kick_code().unwrap()));
        assert!(ali.check_own_bio(&ali.my_kick_code().unwrap()));
        // Ali's bio not read on Cem's side: Cem can't write to him.
        let cem_kick = cem.contact(&ali_for_cem).unwrap();
        assert!(!cem_kick.kick_verified);
        assert!(cem.check_kick_bio(&ali_for_cem, &ali.my_kick_code().unwrap()));
        cem.send(&ali_for_cem, "merhaba", None).unwrap();
        pass(&cem, &ali);
        // Cem isn't proven to Ali yet: held out of sight (no request) until his bio is read.
        assert!(ali.requests().is_empty());
        assert!(ali.check_kick_bio(&cem_id, &cem.my_kick_code().unwrap()));
        let req = ali.requests();
        assert_eq!(req.len(), 1);
        assert_eq!(req[0].contact.kick_name, "cem");
        {
            let s = ali.inner.state.lock().unwrap();
            assert!(!s.contacts.contains_key(&cem_id), "a stranger is not written");
            assert_eq!(s.kick_pins.get(&3), Some(&cem_id), "proven by the bio: trusted for the account");
        }
        // Someone else claiming Cem's account: held as a stranger too, the pin stays Cem's.
        let fake = Keys::generate();
        let fake_dir = Directory::new(3, "cem", vec![Device { pk: Keys::generate().public_key().to_hex(), name: "x".into(), added: 1, kem: None }]);
        ali.inner.apply_sender(&proto::parse_directory(&proto::directory_event(&fake, &fake_dir).unwrap()).unwrap());
        assert_eq!(ali.inner.state.lock().unwrap().kick_pins.get(&3), Some(&cem_id));
        // Let in: a contact now, trusted for the account.
        ali.accept_request(&cem_id);
        {
            let s = ali.inner.state.lock().unwrap();
            assert!(s.contacts[&cem_id].accepted);
            assert_eq!(s.kick_pins.get(&3), Some(&cem_id));
        }
        assert_eq!(ali.messages(&cem_id, None, 5).len(), 1);
        // The impostor's next directory is flagged now.
        let (info, _) = ali.inner.apply_sender(&proto::parse_directory(&proto::directory_event(&fake, &fake_dir).unwrap()).unwrap());
        assert!(info.key_changed);
        ali.reset();
        cem.reset();
    }

    #[test]
    fn kick_name_change_drops_the_proof() {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let (ali, _) = open("name-ali", &rt);
        let (berk_id, berk_dev) = (Keys::generate(), Keys::generate());
        let now = Timestamp::now().as_secs();
        let dir_at = |name: &str, at: u64| {
            let d = Directory::new(2, name, vec![Device { pk: berk_dev.public_key().to_hex(), name: "p".into(), added: 1, kem: None }]);
            proto::parse_directory(&sign_dir(&berk_id, &d, at)).unwrap()
        };
        let peer = ali.inner.apply_profile(&dir_at("berk", now - 100), false, true).identity;
        assert!(ali.inner.mark_kick_verified(&peer).unwrap().kick_verified);
        // Only the case changed: still proven.
        assert!(ali.inner.apply_profile(&dir_at("Berk", now - 50), false, false).kick_verified);
        // Another name: the proof is gone, and it shows.
        let info = ali.inner.apply_profile(&dir_at("someone_else", now - 10), false, false);
        assert!(!info.kick_verified);
        assert!(info.key_changed);
        ali.reset();
    }

    #[test]
    fn deleted_stay_deleted_and_times_are_clamped() {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let (ali, berk, ali_id, berk_id) = pair("del-ali", "del-berk", &rt);
        berk.accept_request(&ali_id);
        ali.send(&berk_id, "sil beni", None).unwrap();
        let wrap = ali.inner.outbox.lock().unwrap().drain().map(|(_, (_, _, w))| w).next().unwrap();
        let to_berk = |ev: Event| berk.inner.on_relay_event(RelayEvent::Event { relay: 0, sub: SUB_INBOX.into(), event: Box::new(ev) });
        to_berk(wrap.clone());
        let id = berk.messages(&ali_id, None, 5)[0].id.clone();
        assert!(berk.delete_message(&ali_id, &id));
        // The wrap's id has left the seen list: still not back.
        berk.inner.state.lock().unwrap().seen.clear();
        to_berk(wrap);
        assert!(berk.messages(&ali_id, None, 5).is_empty());

        // Dated a day ahead: shown at most a little ahead of this clock.
        let now = Timestamp::now().as_secs();
        let rumor = EventBuilder::new(Kind::PrivateDirectMessage, "gelecek")
            .tag(Tag::public_key(PublicKey::from_hex(&berk_id).unwrap()))
            .tag(Tag::parse([proto::FROM_TAG, &ali_id]).unwrap())
            .custom_created_at(Timestamp::from_secs(now + 86_400))
            .finalize_unsigned(ali.inner.device.public_key());
        to_berk(proto::wrap(&ali.inner.device, &rumor, &berk.inner.device.public_key().into(), Kind::GiftWrap, Some(proto::EXPIRE_MESSAGE)).unwrap());
        let got = berk.messages(&ali_id, None, 5);
        assert_eq!(got.len(), 1);
        assert!(got[0].at <= Timestamp::now().as_secs() + AT_SKEW);

        // Older than messages are kept on relays: a replay, dropped.
        let old = EventBuilder::new(Kind::PrivateDirectMessage, "eski")
            .tag(Tag::public_key(PublicKey::from_hex(&berk_id).unwrap()))
            .tag(Tag::parse([proto::FROM_TAG, &ali_id]).unwrap())
            .custom_created_at(Timestamp::from_secs(now - proto::EXPIRE_MESSAGE - 3600))
            .finalize_unsigned(ali.inner.device.public_key());
        to_berk(proto::wrap(&ali.inner.device, &old, &berk.inner.device.public_key().into(), Kind::GiftWrap, Some(proto::EXPIRE_MESSAGE)).unwrap());
        assert_eq!(berk.messages(&ali_id, None, 5).len(), 1);
        ali.reset();
        berk.reset();
    }

    #[test]
    fn global_key_limits() {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let (ali, berk, ali_id, _) = pair("lim-ali", "lim-berk", &rt);
        assert!(ali.set_write_key(Some("1234".into())));
        ali.inner.outbox.lock().unwrap().clear();
        let held = |m: &Messenger| m.requests().iter().map(|r| r.messages.len()).sum::<usize>();
        let now = Timestamp::now().as_secs();
        // Wrong keys from everyone together hit the hour's limit: even the right one isn't tried.
        ali.inner.key_failures.lock().unwrap().extend(std::iter::repeat_n(now, KEY_FAILURES_PER_HOUR));
        berk.set_contact_key(&ali_id, Some("1234".into()));
        berk.send(&ali_id, "dogru", None).unwrap();
        pass(&berk, &ali);
        assert_eq!(held(&ali), 0);
        ali.inner.key_failures.lock().unwrap().clear();
        berk.send(&ali_id, "dogru yine", None).unwrap();
        pass(&berk, &ali);
        assert_eq!(held(&ali), 1);
        // "Wrong key" answers past the hour's limit: none sent.
        ali.inner.key_replies.lock().unwrap().extend(std::iter::repeat_n(now, KEY_REPLIES_PER_HOUR));
        berk.set_contact_key(&ali_id, Some("0000".into()));
        berk.send(&ali_id, "yanlis", None).unwrap();
        pass(&berk, &ali);
        assert!(ali.inner.outbox.lock().unwrap().is_empty());
        assert_eq!(ali.inner.key_failures.lock().unwrap().len(), 1);
        ali.reset();
        berk.reset();
    }
}

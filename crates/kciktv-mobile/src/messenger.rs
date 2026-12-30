//! End-to-end encrypted direct messages (kciktv-messenger) for Kotlin: `SecureMessenger`, its
//! listener and the records it hands over. The listener is called on the messenger's runtime;
//! the Kotlin side moves to the main thread where it has to.

use kciktv_messenger as m;
use std::sync::{Arc, LazyLock};
use tokio::runtime::Runtime;

/// The relay sockets, the outbox timers and the store's saver outlive every call: their own runtime.
static RUNTIME: LazyLock<Runtime> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .thread_name("kciktv-messenger")
        .enable_all()
        .build()
        .expect("messenger runtime")
});

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum SecureError {
    #[error("{0}")]
    Failed(String),
    #[error("unknown contact")]
    UnknownContact,
    #[error("no Kick account linked")]
    NoKickAccount,
    #[error("wrong password")]
    WrongPassword,
    #[error("not an exported key")]
    NotAKey,
    #[error("the key belongs to another Kick account")]
    OtherKickAccount,
    #[error("too many devices")]
    TooManyDevices,
    /// This user's Kick bio doesn't carry their code: nothing goes out.
    #[error("this Kick account isn't proven yet")]
    NotProven,
    /// Theirs doesn't: nothing goes to them.
    #[error("their Kick account isn't proven")]
    PeerNotProven,
}

impl From<m::MessengerError> for SecureError {
    fn from(e: m::MessengerError) -> Self {
        match e {
            m::MessengerError::UnknownContact => SecureError::UnknownContact,
            m::MessengerError::NoKickAccount => SecureError::NoKickAccount,
            m::MessengerError::WrongPassword => SecureError::WrongPassword,
            m::MessengerError::NotAKey => SecureError::NotAKey,
            m::MessengerError::OtherKickAccount => SecureError::OtherKickAccount,
            m::MessengerError::TooManyDevices => SecureError::TooManyDevices,
            m::MessengerError::NotProven => SecureError::NotProven,
            m::MessengerError::PeerNotProven => SecureError::PeerNotProven,
            other => SecureError::Failed(other.to_string()),
        }
    }
}

/// Who a Kick account is on KCIKTV.
#[derive(Debug, Clone, uniffi::Enum)]
pub enum SecureLookup {
    /// The identity whose code is in the account's bio.
    Found { contact: SecureContact },
    /// Someone claims the account, but its bio carries no claimant's code.
    Unproven,
    /// Nobody uses KCIKTV encrypted messages with it.
    Missing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SecureStatus {
    Pending,
    Sent,
    Failed,
    Received,
    /// On one of their devices.
    Delivered,
    /// They opened it (theirs: read here).
    Read,
}

impl From<m::MessageStatus> for SecureStatus {
    fn from(s: m::MessageStatus) -> Self {
        match s {
            m::MessageStatus::Pending => SecureStatus::Pending,
            m::MessageStatus::Sent => SecureStatus::Sent,
            m::MessageStatus::Failed => SecureStatus::Failed,
            m::MessageStatus::Received => SecureStatus::Received,
            m::MessageStatus::Delivered => SecureStatus::Delivered,
            m::MessageStatus::Read => SecureStatus::Read,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct SecureMessage {
    pub id: String,
    pub mine: bool,
    pub text: String,
    /// UNIX seconds.
    pub at: u64,
    pub status: SecureStatus,
    pub reply_to: Option<String>,
}

impl From<m::Message> for SecureMessage {
    fn from(x: m::Message) -> Self {
        SecureMessage { id: x.id, mine: x.mine, text: x.text, at: x.at, status: x.status.into(), reply_to: x.reply_to }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct SecureContact {
    /// Their identity key (hex): the conversation's id.
    pub identity: String,
    pub kick_id: i64,
    pub kick_name: String,
    pub devices: u32,
    pub verified: bool,
    /// A different key showed up for this Kick account after the first one was trusted.
    pub key_changed: bool,
    /// They proved the Kick account is theirs (a line in a Kick chat from it).
    pub kick_verified: bool,
    /// They ask strangers for their message key.
    pub key_required: bool,
    /// Their key is set here (it goes with my messages).
    pub has_key: bool,
    /// They turned my message down for a wrong (or missing) key: tries left (0: no more).
    pub key_rejected: Option<u8>,
}

impl From<m::ContactInfo> for SecureContact {
    fn from(c: m::ContactInfo) -> Self {
        SecureContact {
            identity: c.identity,
            kick_id: c.kick_id,
            kick_name: c.kick_name,
            devices: c.devices,
            verified: c.verified,
            key_changed: c.key_changed,
            kick_verified: c.kick_verified,
            key_required: c.key_required,
            has_key: c.has_key,
            key_rejected: c.key_rejected,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct SecureConversation {
    pub contact: SecureContact,
    pub last: Option<SecureMessage>,
    pub unread: u32,
    pub prefs: SecureChatPrefs,
}

/// Who may write to me straight in (the rest: requests; with Nobody: dropped).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SecureWritePolicy {
    Everyone,
    KickVerified,
    Contacts,
    Nobody,
}

impl From<m::WritePolicy> for SecureWritePolicy {
    fn from(p: m::WritePolicy) -> Self {
        match p {
            m::WritePolicy::Everyone => SecureWritePolicy::Everyone,
            m::WritePolicy::KickVerified => SecureWritePolicy::KickVerified,
            m::WritePolicy::Contacts => SecureWritePolicy::Contacts,
            m::WritePolicy::Nobody => SecureWritePolicy::Nobody,
        }
    }
}

impl From<SecureWritePolicy> for m::WritePolicy {
    fn from(p: SecureWritePolicy) -> Self {
        match p {
            SecureWritePolicy::Everyone => m::WritePolicy::Everyone,
            SecureWritePolicy::KickVerified => m::WritePolicy::KickVerified,
            SecureWritePolicy::Contacts => m::WritePolicy::Contacts,
            SecureWritePolicy::Nobody => m::WritePolicy::Nobody,
        }
    }
}

/// How one conversation is handled on this device.
#[derive(Debug, Clone, Default, uniffi::Record)]
pub struct SecureChatPrefs {
    /// No notifications until then (UNIX seconds; u64::MAX: until turned back on; 0: not muted).
    pub muted_until: u64,
    /// Pinned to the top (when, UNIX seconds; 0: not pinned).
    pub pinned_at: u64,
    pub no_sound: bool,
    pub no_vibrate: bool,
    pub marked_unread: bool,
    pub blocked: bool,
}

impl From<m::ChatPrefs> for SecureChatPrefs {
    fn from(p: m::ChatPrefs) -> Self {
        SecureChatPrefs {
            muted_until: p.muted_until,
            pinned_at: p.pinned_at,
            no_sound: p.no_sound,
            no_vibrate: p.no_vibrate,
            marked_unread: p.marked_unread,
            blocked: p.blocked,
        }
    }
}

impl From<SecureChatPrefs> for m::ChatPrefs {
    fn from(p: SecureChatPrefs) -> Self {
        m::ChatPrefs {
            muted_until: p.muted_until,
            pinned_at: p.pinned_at,
            no_sound: p.no_sound,
            no_vibrate: p.no_vibrate,
            marked_unread: p.marked_unread,
            blocked: p.blocked,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct SecureDevice {
    pub key: String,
    pub name: String,
    pub added: u64,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct SecureIdentity {
    pub identity: String,
    pub npub: String,
    pub device: String,
    pub device_name: String,
    pub kick_id: i64,
    pub kick_name: String,
    pub devices: Vec<SecureDevice>,
}

/// Messages held from someone not proven yet.
#[derive(Debug, Clone, uniffi::Record)]
pub struct SecureRequest {
    pub contact: SecureContact,
    pub messages: Vec<SecureMessage>,
}

/// A contact's presence.
#[derive(uniffi::Record)]
pub struct SecurePresence {
    pub online: bool,
    pub last_seen: u64,
}

/// What a `SecureMessenger` reports.
#[uniffi::export(with_foreign)]
pub trait SecureMessengerListener: Send + Sync {
    fn on_message(&self, peer: String, message: SecureMessage);
    fn on_status(&self, peer: String, id: String, status: SecureStatus);
    fn on_relays(&self, connected: u32, total: u32);
    fn on_contact(&self, contact: SecureContact);
    /// A contact's presence changed (only for the chat being watched, see `watch_presence`).
    fn on_presence(&self, peer: String, online: bool, last_seen: u64);
    /// Someone not proven yet wrote: held as a request (check their Kick bio with `check_kick_bio`).
    fn on_request(&self, contact: SecureContact);
    /// POST anything to each URL (UnifiedPush endpoints): a message for that device is on the relays.
    fn on_wake(&self, urls: Vec<String>);
}

struct Bridge(Arc<dyn SecureMessengerListener>);

impl m::MessengerListener for Bridge {
    fn on_message(&self, peer: String, message: m::Message) {
        self.0.on_message(peer, message.into());
    }
    fn on_status(&self, peer: String, id: String, status: m::MessageStatus) {
        self.0.on_status(peer, id, status.into());
    }
    fn on_relays(&self, connected: u32, total: u32) {
        self.0.on_relays(connected, total);
    }
    fn on_contact(&self, contact: m::ContactInfo) {
        self.0.on_contact(contact.into());
    }
    fn on_presence(&self, peer: String, online: bool, last_seen: u64) {
        self.0.on_presence(peer, online, last_seen);
    }
    fn on_request(&self, contact: m::ContactInfo) {
        self.0.on_request(contact.into());
    }
    fn on_wake(&self, urls: Vec<String>) {
        self.0.on_wake(urls);
    }
}

/// The relays a new messenger uses (shown before turning it on).
#[uniffi::export]
pub fn secure_default_relays() -> Vec<String> {
    kciktv_messenger::relay::DEFAULT_RELAYS.iter().map(|s| s.to_string()).collect()
}

/// The relays every client joins while its own are mostly down.
#[uniffi::export]
pub fn secure_backup_relays() -> Vec<String> {
    kciktv_messenger::relay::BACKUP_RELAYS.iter().map(|s| s.to_string()).collect()
}

/// A relay address the user may add: wss:// (ws:// for one of their own).
#[uniffi::export]
pub fn secure_relay_url_ok(url: String) -> bool {
    kciktv_messenger::proto::relay_url_ok(url.trim().trim_end_matches('/'), true)
}

/// A relay in use and whether it is connected.
#[derive(Debug, Clone, uniffi::Record)]
pub struct SecureRelay {
    pub url: String,
    pub up: bool,
    /// A backup relay, joined because the user's own were down.
    pub backup: bool,
}

/// One user's encrypted messages: keys, contacts and history sealed in `dir` under `key` (32 bytes the
/// app keeps in its own secret store), relays on the messenger runtime.
#[derive(uniffi::Object)]
pub struct SecureMessenger {
    inner: m::Messenger,
}

#[uniffi::export]
impl SecureMessenger {
    #[uniffi::constructor]
    pub fn open(
        dir: String,
        key: Vec<u8>,
        device_name: String,
        listener: Arc<dyn SecureMessengerListener>,
    ) -> Result<Arc<Self>, SecureError> {
        let key: [u8; 32] = key.try_into().map_err(|_| SecureError::Failed("key must be 32 bytes".into()))?;
        let inner = m::Messenger::open(RUNTIME.handle().clone(), dir.into(), key, device_name, Arc::new(Bridge(listener)))?;
        Ok(Arc::new(SecureMessenger { inner }))
    }

    pub fn me(&self) -> SecureIdentity {
        let i = self.inner.me();
        SecureIdentity {
            identity: i.identity,
            npub: i.npub,
            device: i.device,
            device_name: i.device_name,
            kick_id: i.kick_id,
            kick_name: i.kick_name,
            devices: i.devices.into_iter().map(|d| SecureDevice { key: d.pk, name: d.name, added: d.added }).collect(),
        }
    }

    /// The signed-in Kick account: published in this user's directory so others can find them.
    pub fn set_kick_account(&self, kick_id: i64, kick_name: String) {
        // Signs (cheap); sending runs on the messenger runtime.
        self.inner.set_kick_account(kick_id, kick_name);
    }

    pub fn start(&self) {
        self.inner.start();
    }

    pub fn stop(&self) {
        self.inner.stop();
    }

    pub fn relays(&self) -> Vec<String> {
        self.inner.relays()
    }

    /// Another list (wss://, at most 12): the relays start again on it. False when nothing changed.
    pub fn set_relays(&self, relays: Vec<String>) -> bool {
        self.inner.set_relays(relays)
    }

    /// Back to the default relays.
    pub fn reset_relays(&self) -> bool {
        self.inner.reset_relays()
    }

    /// The relays in use: the user's, then the backups while they are on.
    pub fn relay_status(&self) -> Vec<SecureRelay> {
        self.inner.relay_status().into_iter().map(|r| SecureRelay { url: r.url, up: r.up, backup: r.backup }).collect()
    }

    pub fn send(&self, peer: String, text: String, reply_to: Option<String>) -> Result<SecureMessage, SecureError> {
        Ok(self.inner.send(&peer, &text, reply_to)?.into())
    }

    pub fn contact(&self, peer: String) -> Option<SecureContact> {
        self.inner.contact(&peer).map(Into::into)
    }

    pub fn conversations(&self) -> Vec<SecureConversation> {
        self.inner
            .conversations()
            .into_iter()
            .map(|c| SecureConversation { contact: c.contact.into(), last: c.last.map(Into::into), unread: c.unread, prefs: c.prefs.into() })
            .collect()
    }

    /// Up to `limit` messages older than `before` (UNIX seconds; none for the newest), oldest first.
    pub fn messages(&self, peer: String, before: Option<u64>, limit: u32) -> Vec<SecureMessage> {
        self.inner.messages(&peer, before, limit).into_iter().map(Into::into).collect()
    }

    pub fn unread_total(&self) -> u32 {
        self.inner.unread_total()
    }

    pub fn mark_read(&self, peer: String) {
        self.inner.mark_read(&peer);
    }

    pub fn delete_conversation(&self, peer: String) {
        self.inner.delete_conversation(&peer);
    }

    /// My message key (4 digits), if strangers are asked for one.
    pub fn write_key(&self) -> Option<String> {
        self.inner.write_key()
    }

    /// Asks strangers for this key (4 digits; None: not asked). False: not 4 digits.
    pub fn set_write_key(&self, key: Option<String>) -> bool {
        self.inner.set_write_key(key)
    }

    /// A new random 4-digit key (not set yet).
    pub fn new_write_key(&self) -> String {
        m::Messenger::new_write_key()
    }

    /// Their message key as the user typed it (None: forget it).
    pub fn set_contact_key(&self, peer: String, key: Option<String>) {
        self.inner.set_contact_key(&peer, key);
    }

    pub fn write_policy(&self) -> SecureWritePolicy {
        self.inner.write_policy().into()
    }

    pub fn set_write_policy(&self, policy: SecureWritePolicy) {
        self.inner.set_write_policy(policy.into());
    }

    /// How a conversation is handled here (muted, pinned, sound, vibration, blocked).
    pub fn chat_prefs(&self, peer: String) -> SecureChatPrefs {
        self.inner.chat_prefs(&peer).into()
    }

    pub fn set_chat_prefs(&self, peer: String, prefs: SecureChatPrefs) {
        self.inner.set_chat_prefs(&peer, prefs.into());
    }

    /// Whether a message from them should alert now (not blocked, not muted).
    pub fn alerts(&self, peer: String) -> bool {
        self.inner.alerts(&peer)
    }

    /// Empties a conversation here (it stays in the list).
    pub fn clear_conversation(&self, peer: String) {
        self.inner.clear_conversation(&peer);
    }

    /// Deletes one message here only.
    pub fn delete_message(&self, peer: String, id: String) -> bool {
        self.inner.delete_message(&peer, &id)
    }

    /// 60 digits, the same on both sides when no one is in between.
    pub fn safety_code(&self, peer: String) -> Option<String> {
        self.inner.safety_code(&peer)
    }

    pub fn set_verified(&self, peer: String, verified: bool) {
        self.inner.set_verified(&peer, verified);
    }

    /// Links the device whose code (`kciktv-link:1:…`, its QR code) was scanned: it joins this
    /// user's directory and gets the contacts and history.
    pub fn link_device(&self, offer: String) -> Result<SecureDevice, SecureError> {
        let d = self.inner.link_device(&offer)?;
        Ok(SecureDevice { key: d.pk, name: d.name, added: d.added })
    }

    /// Takes a linked device off the directory (never this one).
    pub fn remove_device(&self, key: String) -> bool {
        self.inner.remove_device(&key)
    }

    /// The code this user puts in their Kick bio to prove the account (none before it is known).
    pub fn my_kick_code(&self) -> Option<String> {
        self.inner.my_kick_code()
    }

    /// A contact's Kick bio as Kick shows it: true (and marked) when it carries their code; without
    /// it they are unproven again (the code has to stay).
    pub fn check_kick_bio(&self, peer: String, bio: String) -> bool {
        self.inner.check_kick_bio(&peer, &bio)
    }

    /// Whether this user's own Kick bio carried their code when last read (else nothing is sent
    /// or let in).
    pub fn own_proven(&self) -> bool {
        self.inner.own_proven()
    }

    /// This user's own Kick bio as Kick shows it now: true when it carries their code.
    pub fn check_own_bio(&self, bio: String) -> bool {
        self.inner.check_own_bio(&bio)
    }

    /// The app is on screen (or not).
    pub fn set_present(&self, on: bool) {
        self.inner.set_present(on);
    }

    /// The chat open now (`None`: none): only its presence is asked for.
    pub fn watch_presence(&self, peer: Option<String>) {
        self.inner.watch_presence(peer);
    }

    /// Whether a contact is on screen, and when they last were (UNIX seconds, 0 = unknown).
    pub fn presence(&self, peer: String) -> SecurePresence {
        let p = self.inner.presence(&peer);
        SecurePresence { online: p.online, last_seen: p.last_seen }
    }

    pub fn share_presence(&self) -> bool {
        self.inner.share_presence()
    }

    /// Presence on or off; off works both ways (none given, none shown).
    pub fn set_share_presence(&self, on: bool) {
        self.inner.set_share_presence(on);
    }

    /// Messages held from people not proven yet, newest first.
    pub fn requests(&self) -> Vec<SecureRequest> {
        self.inner
            .requests()
            .into_iter()
            .map(|r| SecureRequest { contact: r.contact.into(), messages: r.messages.into_iter().map(Into::into).collect() })
            .collect()
    }

    /// Lets someone's messages in (now and from now on).
    pub fn accept_request(&self, peer: String) {
        self.inner.accept_request(&peer);
    }

    pub fn delete_request(&self, peer: String) {
        self.inner.delete_request(&peer);
    }

    /// This device's UnifiedPush endpoint, if any.
    pub fn push_endpoint(&self) -> Option<String> {
        self.inner.push_endpoint()
    }

    /// A new UnifiedPush endpoint (none: off). Only people who may write learn it.
    pub fn set_push_endpoint(&self, url: Option<String>) {
        self.inner.set_push_endpoint(url);
    }

    /// Only proven people may write (the rest: requests).
    pub fn only_verified(&self) -> bool {
        self.inner.only_verified()
    }

    pub fn set_only_verified(&self, on: bool) {
        self.inner.set_only_verified(on);
    }

    pub fn share_read_receipts(&self) -> bool {
        self.inner.share_read_receipts()
    }

    /// Read receipts on or off; off works both ways (none sent, none shown).
    pub fn set_share_read_receipts(&self, on: bool) {
        self.inner.set_share_read_receipts(on);
    }

    /// Forgets keys, contacts and messages.
    pub fn reset(&self) {
        self.inner.reset();
    }

    /// Writes pending changes now (the app going to the background).
    pub fn flush(&self) {
        self.inner.flush();
    }
}

#[uniffi::export(async_runtime = "tokio")]
impl SecureMessenger {
    /// The KCIKTV user behind a Kick account (looked up on the relays): only the one whose code is
    /// in the account's Kick bio (`bio`, when known).
    pub async fn find_kick_user(&self, kick_id: i64, bio: Option<String>) -> SecureLookup {
        let inner = self.inner.clone();
        // The query waits on relay answers the messenger runtime delivers.
        match RUNTIME.spawn(async move { inner.find_kick_user(kick_id, bio).await }).await {
            Ok(m::KickLookup::Found(c)) => SecureLookup::Found { contact: c.into() },
            Ok(m::KickLookup::Unproven) => SecureLookup::Unproven,
            Ok(m::KickLookup::Missing) | Err(_) => SecureLookup::Missing,
        }
    }

    /// The identity sealed under `password` (text for a QR or to paste on another device).
    pub async fn export_identity(&self, password: String) -> Result<String, SecureError> {
        let inner = self.inner.clone();
        // scrypt takes a moment: off the caller's thread.
        RUNTIME.spawn_blocking(move || inner.export_identity(&password)).await.map_err(|e| SecureError::Failed(e.to_string()))?.map_err(Into::into)
    }

    /// Takes over an identity exported elsewhere (same Kick account); returns it. Reopen the messenger after.
    pub async fn import_identity(&self, text: String, password: String) -> Result<String, SecureError> {
        let inner = self.inner.clone();
        RUNTIME.spawn(async move { inner.import_identity(&text, &password).await }).await.map_err(|e| SecureError::Failed(e.to_string()))?.map_err(Into::into)
    }
}

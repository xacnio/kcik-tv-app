//! End-to-end encrypted direct messages between KCIKTV users (`kciktv-messenger`): one messenger per Kick
//! account, its store sealed under a vault-kept key. Off until turned on, since that publishes the account's
//! KCIKTV use. Nothing secret (keys, message text, push addresses) is ever logged.

use crate::{system::prefs, system::rt, account::session, account::vault};
use gpui::App;
use kciktv_core::models::channel::ChannelDetail;
use kciktv_messenger::proto::{self, ProtoError};
use kciktv_messenger::{
    ChatPrefs, ContactInfo, ConversationInfo, KickLookup, Message, MessageStatus, Messenger,
    MessengerError, MessengerListener, Presence, RequestInfo, WritePolicy,
};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

/// How often the messenger's events are taken in.
const TICK: Duration = Duration::from_millis(300);
/// A contact's Kick bio is read at most this often (unless asked).
const BIO_EVERY: Duration = Duration::from_secs(600);
/// The user's own Kick bio is read again this often while the app runs: without the code in it,
/// nothing is sent or let in.
const OWN_BIO_EVERY: Duration = Duration::from_secs(6 * 3600);
/// Looking a Kick channel up gives up after this long.
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(20);
/// Waking a device (a POST to its push address) gives up after this long.
const WAKE_TIMEOUT: Duration = Duration::from_secs(20);
/// Before asking the relays whether the account has a key elsewhere: at most this long for one to connect.
const RELAY_WAIT: Duration = Duration::from_secs(10);
/// Messages a conversation shows (the newest).
pub const HISTORY: u32 = 200;
/// One toast per conversation this often at most.
const TOAST_GAP: Duration = Duration::from_secs(2);
/// After a request is accepted its messages come in as new: no toasts for them meanwhile.
const QUIET_AFTER_ACCEPT: Duration = Duration::from_secs(5);
const KICK_PROFILE_SETTINGS: &str = "https://kick.com/settings/profile";
const STORE_KEY_FILE: &str = "store.key";
const STORE_FILE: &str = "messenger.bin";

/// Where the account's encrypted messages are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Not turned on for this account (or nobody is signed in).
    Off,
    /// The vault is locked: the store's key can't be read yet.
    Locked,
    /// Turning on: the relays are asked whether this account has a key on another device.
    Checking,
    /// This account's key is on another device: it is imported here (or a new one is made).
    Elsewhere,
    /// Showing a code for the phone to scan: this computer becomes one of its devices.
    Linking,
    On,
    /// The store couldn't be opened.
    Failed,
}

/// A Kick name looked up for a new conversation.
pub enum Lookup {
    Found(ContactInfo),
    /// The Kick user exists but doesn't use encrypted messages (their name as Kick shows it).
    NotFound(String),
    /// Someone uses encrypted messages with the account, but its bio doesn't carry their code.
    NotProven(String),
    NoUser,
    Off,
}

enum Event {
    Message {
        instance: u64,
        peer: String,
        message: Message,
    },
    Request {
        instance: u64,
        peer: String,
    },
}

struct State {
    messenger: Option<Messenger>,
    /// The listener instance of the open messenger (events of a closed one are dropped).
    instance: u64,
    /// The account the state is for (0: nobody).
    user: i64,
    phase: Phase,
    /// Opening failed for this account (not tried again until the user asks).
    failed_for: i64,
    /// [`Phase::Elsewhere`]: the identity (hex) the relays have for this account.
    elsewhere: Option<String>,
    /// A turning-on check running (a newer one, or turning off, makes it stale).
    flow: u64,
    /// The conversation on screen in the Chats page.
    open: Option<String>,
    /// A window of the app is in sight and focused.
    present: bool,
    /// When each contact's Kick bio was read last.
    bio_read: HashMap<String, Instant>,
    /// Kick bios being read now.
    checking: HashSet<String>,
    /// Kick pictures by name (lowercase), and names already asked for.
    avatars: HashMap<String, String>,
    avatar_asked: HashSet<String>,
    /// Whether the user's own Kick bio carries their code (none: not known yet).
    own_bio: Option<bool>,
    own_bio_busy: bool,
    /// The own bio was read (or tried) since the account opened.
    own_bio_tried: bool,
    /// When the own bio was last read (it is read again every [`OWN_BIO_EVERY`]).
    own_bio_at: Option<Instant>,
    /// When each conversation last showed a toast.
    toasted: HashMap<String, Instant>,
    /// Requests just accepted: their messages arrive without toasts for a moment.
    quiet: HashMap<String, Instant>,
    /// Conversations emptied this session: they stay in the list.
    cleared: HashSet<String>,
    /// [`Phase::Linking`]: the code shown (`kciktv-link:1:…`).
    link_code: Option<String>,
    /// Why the last link didn't take (shown on the turning-on screen).
    link_error: Option<&'static str>,
    /// The phone took this computer off its list.
    unlinked: bool,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| {
    Mutex::new(State {
        messenger: None,
        instance: 0,
        user: 0,
        phase: Phase::Off,
        failed_for: 0,
        elsewhere: None,
        flow: 0,
        open: None,
        present: false,
        bio_read: HashMap::new(),
        checking: HashSet::new(),
        avatars: HashMap::new(),
        avatar_asked: HashSet::new(),
        own_bio: None,
        own_bio_busy: false,
        own_bio_tried: false,
        own_bio_at: None,
        toasted: HashMap::new(),
        quiet: HashMap::new(),
        cleared: HashSet::new(),
        link_code: None,
        link_error: None,
        unlinked: false,
    })
});

/// Bumped on any change the Chats page shows.
static GENERATION: AtomicU64 = AtomicU64::new(0);
/// Listener instances handed out.
static INSTANCES: AtomicU64 = AtomicU64::new(0);
static RELAYS_UP: AtomicU32 = AtomicU32::new(0);
/// Message requests waiting (the nav's dot).
static REQUESTS: AtomicU32 = AtomicU32::new(0);
static RELAYS_TOTAL: AtomicU32 = AtomicU32::new(0);
/// The listener instance whose code was scanned (0: none): it is opened again as linked.
static LINKED: AtomicU64 = AtomicU64::new(0);

static EVENTS: LazyLock<(Mutex<Sender<Event>>, Mutex<Receiver<Event>>)> = LazyLock::new(|| {
    let (tx, rx) = channel();
    (Mutex::new(tx), Mutex::new(rx))
});

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

fn bump() {
    GENERATION.fetch_add(1, Ordering::Relaxed);
}

pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

fn post(event: Event) {
    let _ = EVENTS
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .send(event);
}

/// The open messenger once it is on (not while turning on).
fn running() -> Option<Messenger> {
    let st = state();
    (st.phase == Phase::On)
        .then(|| st.messenger.clone())
        .flatten()
}

// ---- the listener ----

struct Bridge {
    instance: u64,
}

impl MessengerListener for Bridge {
    fn on_message(&self, peer: String, message: Message) {
        post(Event::Message {
            instance: self.instance,
            peer,
            message,
        });
        bump();
    }
    fn on_status(&self, _peer: String, _id: String, _status: MessageStatus) {
        bump();
    }
    fn on_relays(&self, connected: u32, total: u32) {
        RELAYS_UP.store(connected, Ordering::Relaxed);
        RELAYS_TOTAL.store(total, Ordering::Relaxed);
        bump();
    }
    fn on_contact(&self, _contact: ContactInfo) {
        bump();
    }
    fn on_presence(&self, _peer: String, _online: bool, _last_seen: u64) {
        bump();
    }
    fn on_request(&self, contact: ContactInfo) {
        post(Event::Request {
            instance: self.instance,
            peer: contact.identity,
        });
        bump();
    }
    fn on_wake(&self, urls: Vec<String>) {
        wake(urls);
    }
    fn on_linked(&self) {
        LINKED.store(self.instance, Ordering::Release);
        bump();
    }
    fn on_unlinked(&self) {
        let mut st = state();
        if st.instance == self.instance {
            st.unlinked = true;
        }
        drop(st);
        bump();
    }
}

static WAKE_CLIENT: LazyLock<Option<reqwest::Client>> = LazyLock::new(|| {
    reqwest::Client::builder()
        .user_agent("KCIKTV")
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(WAKE_TIMEOUT)
        .build()
        .map_err(|_| log::warn!("secure: the wake client could not be made"))
        .ok()
});

/// A push address safe to post to: a public host name (no IP literal), never this machine or its network
/// (the peer chooses it). The messenger filters these too; this is the last check before the request.
async fn public_push_url(url: &str) -> bool {
    let Ok(parsed) = url::Url::parse(url) else {
        return false;
    };
    let Some(url::Host::Domain(host)) = parsed.host() else {
        return false;
    };
    if !matches!(parsed.scheme(), "https" | "http") || !kciktv_core::http::is_public_host(host) {
        return false;
    }
    let port = parsed.port_or_known_default().unwrap_or(443);
    match tokio::net::lookup_host((host, port)).await {
        Ok(addrs) => {
            let addrs: Vec<_> = addrs.collect();
            !addrs.is_empty()
                && addrs
                    .iter()
                    .all(|a| kciktv_core::http::is_public_ip(a.ip()))
        }
        Err(_) => false,
    }
}

/// Wakes the peer's devices: "1" posted to each push address (fire and forget; addresses never logged).
fn wake(urls: Vec<String>) {
    let Some(client) = WAKE_CLIENT.clone() else {
        return;
    };
    let handle = rt::handle();
    for url in urls {
        let client = client.clone();
        handle.spawn(async move {
            if !public_push_url(&url).await {
                log::debug!("secure: a push address was refused");
                return;
            }
            let sent = client
                .post(url.as_str())
                .header(reqwest::header::CONTENT_TYPE, "text/plain")
                .body("1")
                .send()
                .await;
            match sent {
                Ok(r) if !r.status().is_success() => {
                    log::debug!("secure: wake answered {}", r.status().as_u16())
                }
                Ok(_) => {}
                Err(_) => log::debug!("secure: wake failed"),
            }
        });
    }
}

// ---- opening ----

fn store_dir(user: i64) -> Option<PathBuf> {
    Some(
        crate::system::secret::config_dir()?
            .join("messenger")
            .join(user.to_string()),
    )
}

fn device_name() -> String {
    let os = if cfg!(windows) {
        "Windows"
    } else if cfg!(target_os = "macos") {
        "macOS"
    } else {
        "Linux"
    };
    format!("KCIKTV Desktop ({os})")
}

/// The store's key: made the first time, kept only sealed by the vault.
fn store_key(user: i64) -> Result<[u8; 32], Phase> {
    if !vault::is_open() {
        return Err(Phase::Locked);
    }
    let dir = store_dir(user).ok_or(Phase::Failed)?;
    let path = dir.join(STORE_KEY_FILE);
    let purpose = vault::purpose::messenger(user);
    if let Ok(text) = std::fs::read_to_string(&path) {
        match vault::open(&purpose, text.trim()) {
            Some(bytes) if bytes.len() == 32 => {
                let mut key = [0u8; 32];
                key.copy_from_slice(&bytes);
                return Ok(key);
            }
            _ if !vault::is_open() => return Err(Phase::Locked),
            _ => {
                log::warn!("secure: the store key doesn't open");
                // Without a store there is nothing to lose: a new key.
                if dir.join(STORE_FILE).exists() {
                    return Err(Phase::Failed);
                }
            }
        }
    }
    let mut key = [0u8; 32];
    if getrandom::fill(&mut key).is_err() {
        return Err(Phase::Failed);
    }
    let sealed = vault::seal(&purpose, &key).ok_or(Phase::Locked)?;
    std::fs::create_dir_all(&dir).map_err(|_| Phase::Failed)?;
    crate::system::secret::write_private(&path, sealed.as_bytes()).map_err(|e| {
        log::warn!("secure: saving the store key failed: {e}");
        Phase::Failed
    })?;
    Ok(key)
}

/// Opens the account's messenger (not connected yet).
fn open_messenger(user: i64) -> Result<(Messenger, u64), Phase> {
    let key = store_key(user)?;
    let dir = store_dir(user).ok_or(Phase::Failed)?;
    let instance = INSTANCES.fetch_add(1, Ordering::Relaxed) + 1;
    Messenger::open(
        rt::handle(),
        dir,
        key,
        device_name(),
        Arc::new(Bridge { instance }),
    )
    .map(|m| (m, instance))
    .map_err(|e| {
        log::warn!("secure: opening failed ({})", error_kind(&e));
        Phase::Failed
    })
}

/// The error's kind, for the log (never its details).
fn error_kind(e: &MessengerError) -> &'static str {
    match e {
        MessengerError::Store(_) => "store",
        MessengerError::Proto(_) => "proto",
        MessengerError::UnknownContact => "unknown contact",
        MessengerError::NoKickAccount => "no kick account",
        MessengerError::InvalidKey => "invalid key",
        MessengerError::InvalidLink => "invalid link",
        MessengerError::TooManyDevices => "too many devices",
        MessengerError::Offline => "offline",
        MessengerError::WrongPassword => "wrong password",
        MessengerError::NotAKey => "not a key",
        MessengerError::OtherKickAccount => "other kick account",
        MessengerError::NotHolder => "not the key's holder",
        MessengerError::NotProven => "own account not proven",
        MessengerError::PeerNotProven => "their account not proven",
    }
}

/// Lets go of the open messenger (its state stays on disk).
fn close(st: &mut State) {
    if let Some(m) = st.messenger.take() {
        m.flush();
        m.stop();
    }
    st.flow += 1;
    st.elsewhere = None;
    RELAYS_UP.store(0, Ordering::Relaxed);
    RELAYS_TOTAL.store(0, Ordering::Relaxed);
}

/// Connected and published: on for this account from now on.
fn go_on(st: &mut State, m: &Messenger, user: i64, name: &str) {
    m.set_kick_account(user, name.to_string());
    m.start();
    m.set_present(st.present);
    m.watch_presence(st.open.clone());
    st.phase = Phase::On;
    st.elsewhere = None;
    st.failed_for = 0;
    st.flow += 1;
    if !prefs::get().secure_accounts.contains(&user) {
        prefs::update(|p| p.secure_accounts.push(user));
    }
    log::info!("secure: on");
}

/// The signed-in account (id and Kick name), if any.
fn account() -> Option<(i64, String)> {
    if !session::signed_in() {
        return None;
    }
    session::user()
        .filter(|u| u.id > 0)
        .map(|u| (u.id, u.username))
}

/// Follows the signed-in account: its messenger opened when it is on, the old one closed.
fn reconcile() {
    let linked = LINKED.swap(0, Ordering::AcqRel);
    if linked != 0 && linked == state().instance {
        finish_link();
    }
    let account = account();
    let user = account.as_ref().map(|a| a.0).unwrap_or(0);
    let mut st = state();
    if st.user != user {
        close(&mut st);
        st.user = user;
        st.phase = Phase::Off;
        st.failed_for = 0;
        st.open = None;
        st.bio_read.clear();
        st.checking.clear();
        st.own_bio = None;
        st.own_bio_busy = false;
        st.own_bio_tried = false;
        st.own_bio_at = None;
        st.toasted.clear();
        st.quiet.clear();
        st.link_code = None;
        st.link_error = None;
        st.unlinked = false;
        bump();
    }
    let Some((user, name)) = account else {
        return;
    };
    match st.phase {
        Phase::Checking | Phase::Elsewhere | Phase::Linking => return,
        Phase::On if st.messenger.is_some() => return,
        Phase::Failed if st.failed_for == user => return,
        _ => {}
    }
    // Not turned on for this account: left as it is (off, or what turning on ran into).
    if !prefs::get().secure_accounts.contains(&user) {
        if st.phase == Phase::On {
            close(&mut st);
            st.phase = Phase::Off;
            bump();
        }
        return;
    }
    match open_messenger(user) {
        Ok((m, instance)) => {
            st.instance = instance;
            st.messenger = Some(m.clone());
            go_on(&mut st, &m, user, &name);
            bump();
        }
        Err(phase) => {
            if phase == Phase::Failed {
                st.failed_for = user;
            }
            // Locked: tried again on every tick, drawn again only when it changes.
            if st.phase != phase {
                st.phase = phase;
                bump();
            }
        }
    }
}

/// Runs the encrypted messages for as long as the app runs.
pub fn start(cx: &mut App) {
    static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    // Quitting: what changed in the last seconds is written (the messenger batches its saves).
    cx.on_app_quit(|_| {
        let open = state().messenger.clone();
        if let Some(m) = open {
            m.flush();
        }
        async {}
    })
    .detach();
    cx.spawn(async move |cx| {
        let mut drawn = u64::MAX;
        loop {
            reconcile();
            follow_presence();
            take_in();
            keep_own_bio();
            count_requests();
            let now = generation();
            if now != drawn {
                drawn = now;
                let _ = cx.update(|cx| {
                    crate::pages::chats_page::changed(cx);
                    if let Some(root) = crate::root::current() {
                        root.update(cx, |_, cx| cx.notify());
                    }
                });
            }
            cx.background_executor().timer(TICK).await;
        }
    })
    .detach();
}

/// Reads the user's own Kick bio when the messenger is on and it wasn't read lately.
fn keep_own_bio() {
    let due = {
        let st = state();
        st.phase == Phase::On && !st.own_bio_busy && st.own_bio_at.is_none_or(|t| t.elapsed() >= OWN_BIO_EVERY)
    };
    if due {
        refresh_own_bio();
    }
}

/// Keeps the waiting requests' count (drawn again when it changes).
fn count_requests() {
    let n = running().map(|m| m.requests().len() as u32).unwrap_or(0);
    if REQUESTS.swap(n, Ordering::Relaxed) != n {
        bump();
    }
}

/// Message requests are waiting.
pub fn has_requests() -> bool {
    REQUESTS.load(Ordering::Relaxed) > 0
}

/// The user is in front of the app: a window in sight and focused.
fn follow_presence() {
    let present = crate::system::background::visible() && crate::chat::chat_view::notify::app_focused();
    let mut st = state();
    if st.present == present {
        return;
    }
    st.present = present;
    let Some(m) = st.messenger.clone().filter(|_| st.phase == Phase::On) else {
        return;
    };
    let open = st.open.clone();
    drop(st);
    m.set_present(present);
    if present {
        // The conversation left open while away: what came meanwhile is read now.
        if let Some(peer) = open {
            m.mark_read(&peer);
            bump();
        }
    } else {
        m.flush();
    }
}

/// The messenger's events: toasts, reads and Kick bio checks.
fn take_in() {
    let events: Vec<Event> = EVENTS
        .1
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .try_iter()
        .collect();
    if events.is_empty() {
        return;
    }
    let (m, instance, present, open) = {
        let st = state();
        let Some(m) = st.messenger.clone().filter(|_| st.phase == Phase::On) else {
            return;
        };
        (m, st.instance, st.present, st.open.clone())
    };
    // The newest message of each conversation not on screen.
    let mut toasts: Vec<(String, String)> = Vec::new();
    let mut read_open = false;
    let mut bios: Vec<String> = Vec::new();
    for event in events {
        match event {
            Event::Message {
                instance: i,
                peer,
                message,
            } if i == instance => {
                if message.mine {
                    continue;
                }
                if present && open.as_deref() == Some(peer.as_str()) {
                    read_open = true;
                } else if m.alerts(&peer) {
                    // (Muted or blocked conversations show no toast.)
                    toasts.retain(|(p, _)| *p != peer);
                    toasts.push((peer.clone(), message.text));
                }
                if m.contact(&peer).is_some_and(|c| !c.kick_verified) && !bios.contains(&peer) {
                    bios.push(peer);
                }
            }
            Event::Request { instance: i, peer } if i == instance => {
                // A new requester (their first held message): one toast, no content.
                let first = m
                    .requests()
                    .into_iter()
                    .find(|r| r.contact.identity == peer)
                    .is_some_and(|r| r.messages.len() == 1);
                if first {
                    request_toast(&m, &peer);
                }
                if !bios.contains(&peer) {
                    bios.push(peer);
                }
            }
            _ => {}
        }
    }
    if read_open {
        if let Some(peer) = &open {
            m.mark_read(peer);
        }
    }
    for peer in bios {
        check_bio(&peer, false);
    }
    let mut shown = 0;
    for (peer, text) in toasts {
        {
            let mut st = state();
            if st
                .quiet
                .get(&peer)
                .is_some_and(|t| t.elapsed() < QUIET_AFTER_ACCEPT)
            {
                continue;
            }
            if st
                .toasted
                .get(&peer)
                .is_some_and(|t| t.elapsed() < TOAST_GAP)
            {
                continue;
            }
            st.toasted.insert(peer.clone(), Instant::now());
        }
        if shown >= 3 {
            break;
        }
        shown += 1;
        // Behind the app lock: only that a message came.
        if !vault::is_open() {
            crate::chat::chat_view::notify::toast_goal(
                &crate::system::i18n::t("secure_title"),
                &[&crate::system::i18n::t("secure_notif_hidden")],
                false,
                None,
                crate::chat::chat_view::notify::Goal::SecureHome,
            );
            continue;
        }
        let contact = m.contact(&peer).map(|c| c.kick_name);
        let name = contact
            .clone()
            .unwrap_or_else(|| crate::system::i18n::t("secure_title").to_string());
        // Kick emote tags as their names; silent when the conversation's sound is off.
        let silent = m.chat_prefs(&peer).no_sound;
        let body = crate::chat::emoji_picker::plain(&text).to_string();
        // With their Kick picture (a moment at most; without it if it doesn't come).
        rt::handle().spawn(async move {
            let pic = match contact {
                Some(n) => toast_picture(n).await,
                None => None,
            };
            crate::chat::chat_view::notify::toast_goal(
                &name,
                &[&body],
                silent,
                pic.as_deref(),
                crate::chat::chat_view::notify::Goal::Secure(peer),
            );
        });
    }
    bump();
}

/// "X sent you a message request." (all that shows behind the app lock); a click opens the requests.
fn request_toast(m: &Messenger, peer: &str) {
    use crate::chat::chat_view::notify::{Goal, toast_goal};
    let t = crate::system::i18n::t;
    if !vault::is_open() {
        toast_goal(&t("secure_title"), &[&t("secure_notif_hidden")], false, None, Goal::SecureHome);
        return;
    }
    let name = m.contact(peer).map(|c| c.kick_name).unwrap_or_default();
    let title = t("secure_request_notif_title").to_string();
    let body = crate::system::i18n::tf("secure_request_notif_text", &[&name]).to_string();
    rt::handle().spawn(async move {
        let pic = if name.is_empty() { None } else { toast_picture(name).await };
        toast_goal(&title, &[&body], false, pic.as_deref(), Goal::Requests);
    });
}

/// Someone's Kick picture for a toast, cached as a small PNG (Kick's default when theirs isn't known).
async fn toast_picture(name: String) -> Option<PathBuf> {
    tokio::time::timeout(Duration::from_secs(4), async move {
        let known = state().avatars.get(&name.to_lowercase()).cloned();
        let url = match known {
            Some(u) => u,
            None => match fetch_channel(slug_of(&name)).await {
                Some(channel) => {
                    let u = channel.effective_profile_pic_url();
                    remember_avatar(&name, u.clone());
                    u
                }
                None => String::new(),
            },
        };
        let url = if url.is_empty() {
            kciktv_core::format::default_avatar_url(&name)
        } else {
            url
        };
        // FNV-1a of the address: the same file from one run to the next.
        let mut h: u64 = 0xcbf29ce484222325;
        for b in url.as_bytes() {
            h ^= *b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        let dir = dirs::cache_dir()?.join(crate::system::secret::app_dir_name()).join("toasts");
        let file = dir.join(format!("{h:016x}.png"));
        if file.exists() {
            return Some(file);
        }
        let request = kciktv_core::http::Request::get(url)
            .header("Accept", "image/*,*/*")
            .max_body(8 * 1024 * 1024);
        let reply = rt::http().send_bytes(request).await.ok()?;
        if !(200..300).contains(&reply.status) {
            return None;
        }
        let picture = image::load_from_memory(&reply.bytes).ok()?.thumbnail(96, 96);
        std::fs::create_dir_all(&dir).ok()?;
        let tmp = file.with_extension("tmp");
        picture.save_with_format(&tmp, image::ImageFormat::Png).ok()?;
        std::fs::rename(&tmp, &file).ok()?;
        Some(file)
    })
    .await
    .ok()
    .flatten()
}

// ---- turning on and off ----

pub fn phase() -> Phase {
    let st = state();
    if st.user == 0 {
        return Phase::Off;
    }
    st.phase.clone()
}

/// Turns encrypted messages on; first asks the relays whether the account has a key elsewhere ([`Phase::Elsewhere`]).
pub fn enable() {
    let Some((user, name)) = account() else {
        return;
    };
    let mut st = state();
    if st.user != user || matches!(st.phase, Phase::Checking | Phase::On) {
        return;
    }
    let m = match st.messenger.clone() {
        Some(m) => m,
        None => match open_messenger(user) {
            Ok((m, instance)) => {
                st.instance = instance;
                st.messenger = Some(m.clone());
                m
            }
            Err(phase) => {
                st.failed_for = if phase == Phase::Failed { user } else { 0 };
                st.phase = phase;
                bump();
                return;
            }
        },
    };
    // Turned on here before: this device's identity is the account's.
    if m.me().kick_id == user {
        go_on(&mut st, &m, user, &name);
        bump();
        return;
    }
    st.flow += 1;
    let flow = st.flow;
    st.phase = Phase::Checking;
    drop(st);
    bump();
    log::info!("secure: turning on, looking for a key elsewhere");
    // Connected with no Kick account set yet: nothing of this device is published.
    m.start();
    rt::handle().spawn(async move {
        let waited = Instant::now();
        while RELAYS_UP.load(Ordering::Relaxed) == 0 && waited.elapsed() < RELAY_WAIT {
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        let found = m.kick_claims(user).await.into_iter().next();
        let mut st = state();
        if st.flow != flow || st.user != user || st.phase != Phase::Checking {
            return;
        }
        match found {
            Some(identity) => {
                log::info!("secure: the account has a key on another device");
                st.phase = Phase::Elsewhere;
                st.elsewhere = Some(identity);
            }
            None => go_on(&mut st, &m, user, &name),
        }
        drop(st);
        bump();
    });
}

/// [`Phase::Elsewhere`]: a new identity here after all (the other device keeps its own).
pub fn enable_new_here() {
    let Some((user, name)) = account() else {
        return;
    };
    let mut st = state();
    if st.user != user || st.phase != Phase::Elsewhere {
        return;
    }
    let Some(m) = st.messenger.clone() else {
        return;
    };
    go_on(&mut st, &m, user, &name);
    drop(st);
    bump();
}

/// Turns it off for this account (the keys and conversations stay for next time).
pub fn disable() {
    let user = {
        let mut st = state();
        close(&mut st);
        st.phase = Phase::Off;
        st.failed_for = 0;
        st.user
    };
    prefs::update(|p| p.secure_accounts.retain(|u| *u != user));
    log::info!("secure: off");
    bump();
}

// ---- linking this computer to the phone ----

/// Shows a code for the phone to scan (Chats → settings → Devices → Link a device); nothing here is published meanwhile.
pub fn link_start() {
    let Some((user, _)) = account() else {
        return;
    };
    let mut st = state();
    if st.user != user || matches!(st.phase, Phase::On | Phase::Linking | Phase::Checking) {
        return;
    }
    let m = match st.messenger.clone() {
        Some(m) => m,
        None => match open_messenger(user) {
            Ok((m, instance)) => {
                st.instance = instance;
                st.messenger = Some(m.clone());
                m
            }
            Err(phase) => {
                st.failed_for = if phase == Phase::Failed { user } else { 0 };
                st.phase = phase;
                drop(st);
                bump();
                return;
            }
        },
    };
    m.start();
    st.link_code = Some(m.link_offer());
    st.link_error = None;
    st.flow += 1;
    st.phase = Phase::Linking;
    drop(st);
    log::info!("secure: showing a link code");
    bump();
}

/// The code on screen (while linking).
pub fn link_code() -> Option<String> {
    let st = state();
    (st.phase == Phase::Linking).then(|| st.link_code.clone()).flatten()
}

/// Back from the code: nothing linked.
pub fn link_cancel() {
    let mut st = state();
    if st.phase != Phase::Linking {
        return;
    }
    close(&mut st);
    st.link_code = None;
    st.phase = Phase::Off;
    drop(st);
    bump();
}

/// Why the last link didn't take, if it didn't.
pub fn link_error() -> Option<&'static str> {
    state().link_error
}

/// The code was scanned: reopens as the phone's device and turns on (forgotten if the phone has another Kick account).
fn finish_link() {
    let Some((user, name)) = account() else {
        return;
    };
    let mut st = state();
    if st.user != user {
        return;
    }
    close(&mut st);
    st.link_code = None;
    st.unlinked = false;
    match open_messenger(user) {
        Ok((m, instance)) => {
            if m.me().kick_id != user {
                log::warn!("secure: the phone is on another Kick account; link dropped");
                m.reset();
                st.phase = Phase::Off;
                st.link_error = Some("secure_link_other_account");
            } else {
                st.instance = instance;
                st.messenger = Some(m.clone());
                go_on(&mut st, &m, user, &name);
                st.own_bio = None;
                st.own_bio_tried = false;
                st.own_bio_at = None;
                st.bio_read.clear();
                log::info!("secure: linked to the phone");
            }
        }
        Err(phase) => {
            st.failed_for = if phase == Phase::Failed { user } else { 0 };
            st.phase = phase;
        }
    }
    drop(st);
    bump();
}

/// This computer is linked to the phone (the key is there).
pub fn is_linked() -> bool {
    running().is_some_and(|m| m.is_linked())
}

/// The phone took this computer off its list.
pub fn unlinked() -> bool {
    state().unlinked
}

/// After being taken off: everything here forgotten, off (it can be linked or turned on again).
pub fn forget_unlinked() {
    let user = {
        let mut st = state();
        if let Some(m) = st.messenger.take() {
            m.reset();
        }
        close(&mut st);
        st.unlinked = false;
        st.phase = Phase::Off;
        st.user
    };
    prefs::update(|p| p.secure_accounts.retain(|u| *u != user));
    bump();
}

// ---- moving the identity ----

/// The identity sealed under `password`, as text (`kciktv-key:1:…`).
pub async fn export(password: String) -> Result<String, MessengerError> {
    let m = running().ok_or(MessengerError::NoKickAccount)?;
    tokio::task::spawn_blocking(move || m.export_identity(&password))
        .await
        .unwrap_or(Err(MessengerError::NotAKey))
}

/// Takes over an identity exported on another device (on the tokio runtime); then call [`reopen`] on the UI thread.
pub async fn import(text: String, password: String) -> Result<(), MessengerError> {
    let (m, expected) = {
        let st = state();
        let m = st.messenger.clone().ok_or(MessengerError::NoKickAccount)?;
        match st.phase {
            Phase::Elsewhere => (m, st.elsewhere.clone()),
            Phase::On => (m, None),
            _ => return Err(MessengerError::NoKickAccount),
        }
    };
    if let Some(expected) = expected {
        // No Kick account is set yet (nothing was published), so the messenger can't check the
        // key's account itself: it must be the identity the relays have for this account.
        let (t, p) = (text.clone(), password.clone());
        let keys = tokio::task::spawn_blocking(move || proto::import_key(&t, &p))
            .await
            .map_err(|_| MessengerError::NotAKey)?
            .map_err(|e| match e {
                ProtoError::Invalid("wrong password") => MessengerError::WrongPassword,
                _ => MessengerError::NotAKey,
            })?;
        if keys.public_key().to_hex() != expected {
            return Err(MessengerError::OtherKickAccount);
        }
    }
    m.import_identity(&text, &password).await.map(|_| ())
}

/// After [`import`]: the messenger opened again with the identity taken over, and on.
pub fn reopen() {
    let Some((user, name)) = account() else {
        return;
    };
    let mut st = state();
    if st.user != user {
        return;
    }
    close(&mut st);
    match open_messenger(user) {
        Ok((m, instance)) => {
            st.instance = instance;
            st.messenger = Some(m.clone());
            go_on(&mut st, &m, user, &name);
            st.own_bio = None;
            st.own_bio_tried = false;
            st.own_bio_at = None;
            st.bio_read.clear();
            log::info!("secure: key imported");
        }
        Err(phase) => {
            st.failed_for = if phase == Phase::Failed { user } else { 0 };
            st.phase = phase;
        }
    }
    drop(st);
    bump();
}

// ---- the Chats page ----

/// The conversation on screen in the Chats page: no toasts for it, and read while the window is in front.
pub fn set_open(peer: Option<String>) {
    let mut st = state();
    if st.open == peer {
        return;
    }
    st.open = peer.clone();
    let present = st.present;
    let Some(m) = st.messenger.clone().filter(|_| st.phase == Phase::On) else {
        return;
    };
    drop(st);
    m.watch_presence(peer.clone());
    if let (true, Some(peer)) = (present, peer) {
        m.mark_read(&peer);
    }
    bump();
}

/// Conversations with messages (or emptied here, or pinned): pinned first, then the latest.
pub fn conversations() -> Vec<ConversationInfo> {
    let cleared = state().cleared.clone();
    running()
        .map(|m| {
            m.conversations()
                .into_iter()
                .filter(|c| {
                    c.last.is_some()
                        || c.prefs.pinned_at > 0
                        || cleared.contains(&c.contact.identity)
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn requests() -> Vec<RequestInfo> {
    running().map(|m| m.requests()).unwrap_or_default()
}

/// The newest messages of a conversation, oldest first.
pub fn messages(peer: &str) -> Vec<Message> {
    running()
        .map(|m| m.messages(peer, None, HISTORY))
        .unwrap_or_default()
}

pub fn contact(peer: &str) -> Option<ContactInfo> {
    running()?.contact(peer)
}

pub fn presence(peer: &str) -> Option<Presence> {
    Some(running()?.presence(peer))
}

pub fn unread_total() -> u32 {
    running().map(|m| m.unread_total()).unwrap_or(0)
}

pub fn relays() -> (u32, u32) {
    (
        RELAYS_UP.load(Ordering::Relaxed),
        RELAYS_TOTAL.load(Ordering::Relaxed),
    )
}

/// The relays in use and whether each is connected (the user's, then the backups while they are on).
pub fn relay_status() -> Vec<kciktv_messenger::relay::RelayState> {
    running().map(|m| m.relay_status()).unwrap_or_default()
}

/// The user's own relays.
pub fn own_relays() -> Vec<String> {
    running().map(|m| m.relays()).unwrap_or_default()
}

/// A relay address the user may add (wss://, ws:// for one of their own).
pub fn relay_url_ok(url: &str) -> bool {
    kciktv_messenger::proto::relay_url_ok(url.trim().trim_end_matches('/'), true)
}

/// Another relay list (the relays start again on it); false when nothing changed.
pub fn set_relays(relays: Vec<String>) -> bool {
    let Some(m) = running() else { return false };
    let done = m.set_relays(relays);
    bump();
    done
}

/// Back to the default relays.
pub fn reset_relays() -> bool {
    let Some(m) = running() else { return false };
    let done = m.reset_relays();
    bump();
    done
}

/// Sends `text`, answering the message `reply_to` when given.
pub fn send(peer: &str, text: &str, reply_to: Option<String>) -> Result<(), MessengerError> {
    let m = running().ok_or(MessengerError::NoKickAccount)?;
    let sent = m.send(peer, text, reply_to).map(|_| ());
    if let Err(e) = &sent {
        log::warn!("secure: sending failed ({})", error_kind(e));
    }
    bump();
    sent
}

pub fn delete_conversation(peer: &str) {
    if let Some(m) = running() {
        m.delete_conversation(peer);
        state().cleared.remove(peer);
        bump();
    }
}

/// Now, in UNIX seconds (the messenger's clock).
pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// How a conversation is handled here (muted, pinned, blocked, ...).
pub fn chat_prefs(peer: &str) -> ChatPrefs {
    running().map(|m| m.chat_prefs(peer)).unwrap_or_default()
}

/// Changes how a conversation is handled here.
pub fn update_chat_prefs(peer: &str, change: impl FnOnce(&mut ChatPrefs)) {
    if let Some(m) = running() {
        let mut prefs = m.chat_prefs(peer);
        change(&mut prefs);
        m.set_chat_prefs(peer, prefs);
        bump();
    }
}

/// Empties a conversation here; it stays in the list.
pub fn clear_conversation(peer: &str) {
    if let Some(m) = running() {
        m.clear_conversation(peer);
        state().cleared.insert(peer.to_string());
        bump();
    }
}

/// Deletes one message here only.
pub fn delete_message(peer: &str, id: &str) {
    if let Some(m) = running() {
        if m.delete_message(peer, id) {
            bump();
        }
    }
}

/// Marks a conversation read (also undoes "mark as unread").
pub fn mark_read(peer: &str) {
    if let Some(m) = running() {
        m.mark_read(peer);
        bump();
    }
}

pub fn accept_request(peer: &str) {
    if let Some(m) = running() {
        state().quiet.insert(peer.to_string(), Instant::now());
        m.accept_request(peer);
        bump();
    }
}

pub fn delete_request(peer: &str) {
    if let Some(m) = running() {
        m.delete_request(peer);
        bump();
    }
}

pub fn safety_code(peer: &str) -> Option<String> {
    running()?.safety_code(peer)
}

pub fn set_verified(peer: &str, verified: bool) {
    if let Some(m) = running() {
        m.set_verified(peer, verified);
        bump();
    }
}

pub fn share_presence() -> bool {
    running().is_some_and(|m| m.share_presence())
}

pub fn set_share_presence(on: bool) {
    if let Some(m) = running() {
        m.set_share_presence(on);
        bump();
    }
}

pub fn share_read_receipts() -> bool {
    running().is_some_and(|m| m.share_read_receipts())
}

pub fn set_share_read_receipts(on: bool) {
    if let Some(m) = running() {
        m.set_share_read_receipts(on);
        bump();
    }
}

/// Who may write to the user straight in (the rest become requests, or are dropped).
pub fn write_policy() -> WritePolicy {
    running().map(|m| m.write_policy()).unwrap_or_default()
}

pub fn set_write_policy(policy: WritePolicy) {
    if let Some(m) = running() {
        m.set_write_policy(policy);
        bump();
    }
}

/// The user's message key (4 digits): strangers need it to write.
pub fn write_key() -> Option<String> {
    running()?.write_key()
}

/// Sets (or, with none, turns off) the message key; false when it isn't 4 digits.
pub fn set_write_key(key: Option<String>) -> bool {
    let Some(m) = running() else { return false };
    let done = m.set_write_key(key);
    bump();
    done
}

/// A new random message key.
pub fn new_write_key() -> String {
    Messenger::new_write_key()
}

/// Stores (or forgets) the message key someone shared with the user.
pub fn set_contact_key(peer: &str, key: Option<String>) {
    if let Some(m) = running() {
        m.set_contact_key(peer, key);
        bump();
    }
}

/// The code the user puts in their Kick bio.
pub fn my_code() -> Option<String> {
    running()?.my_kick_code()
}

pub fn profile_settings_url() -> &'static str {
    KICK_PROFILE_SETTINGS
}

// ---- Kick ----

/// Kick's channel path for a name.
pub fn slug_of(name: &str) -> String {
    name.trim()
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("")
        .trim_start_matches('@')
        .to_lowercase()
        .replace('_', "-")
}

async fn fetch_channel(slug: String) -> Option<ChannelDetail> {
    if slug.is_empty() {
        return None;
    }
    match tokio::time::timeout(LOOKUP_TIMEOUT, rt::api().channel(&slug)).await {
        Ok(Ok(channel)) => Some(channel),
        _ => None,
    }
}

fn owner_of(channel: &ChannelDetail) -> Option<i64> {
    channel
        .user_id
        .or_else(|| channel.user.as_ref().and_then(|u| u.id))
}

fn remember_avatar(name: &str, url: String) {
    if url.is_empty() {
        return;
    }
    state().avatars.insert(name.to_lowercase(), url);
    bump();
}

/// A Kick user's picture (Kick's default one until theirs is known; looked up once).
pub fn avatar(name: &str) -> String {
    let key = name.to_lowercase();
    let mut st = state();
    if let Some(url) = st.avatars.get(&key) {
        return url.clone();
    }
    if st.avatar_asked.insert(key) {
        let name = name.to_string();
        rt::handle().spawn(async move {
            if let Some(channel) = fetch_channel(slug_of(&name)).await {
                remember_avatar(&name, channel.effective_profile_pic_url());
            }
        });
    }
    kciktv_core::format::default_avatar_url(name)
}

/// Reads a contact's Kick bio, whose code proves the account; at most every ten minutes per contact unless `force`.
pub fn check_bio(peer: &str, force: bool) {
    let Some(m) = running() else { return };
    let Some(c) = m.contact(peer) else { return };
    {
        let mut st = state();
        if st.checking.contains(peer) {
            return;
        }
        if !force
            && st
                .bio_read
                .get(peer)
                .is_some_and(|t| t.elapsed() < BIO_EVERY)
        {
            return;
        }
        st.checking.insert(peer.to_string());
        st.bio_read.insert(peer.to_string(), Instant::now());
    }
    bump();
    let peer = peer.to_string();
    rt::handle().spawn(async move {
        if let Some(channel) = fetch_channel(slug_of(&c.kick_name)).await {
            remember_avatar(&c.kick_name, channel.effective_profile_pic_url());
            let bio = channel.user.as_ref().and_then(|u| u.bio.clone());
            if let (true, Some(bio)) = (owner_of(&channel) == Some(c.kick_id), bio) {
                m.check_kick_bio(&peer, &bio);
            }
        }
        state().checking.remove(&peer);
        bump();
    });
}

pub fn is_checking(peer: &str) -> bool {
    state().checking.contains(peer)
}

/// Whether the user's own Kick bio carries their code (none: not known yet), and whether it is being read.
pub fn own_bio() -> (Option<bool>, bool) {
    let st = state();
    let known = st.own_bio.or_else(|| st.messenger.as_ref().map(|m| m.own_proven()));
    (known, st.own_bio_busy)
}

/// The own account is proven by its Kick bio (else nothing is sent or let in, and nobody finds it).
pub fn own_proven() -> bool {
    running().is_some_and(|m| m.own_proven())
}

/// Reads the user's own Kick bio the first time it is shown.
pub fn ensure_own_bio() {
    if !state().own_bio_tried {
        refresh_own_bio();
    }
}

/// Reads the user's own Kick bio again (the messenger hears whether the code is there).
pub fn refresh_own_bio() {
    let Some(m) = running() else { return };
    let Some((user, slug)) = session::user().map(|u| {
        let slug = if u.slug.is_empty() {
            slug_of(&u.username)
        } else {
            u.slug
        };
        (u.id, slug)
    }) else {
        return;
    };
    {
        let mut st = state();
        if st.own_bio_busy {
            return;
        }
        st.own_bio_busy = true;
        st.own_bio_tried = true;
        st.own_bio_at = Some(Instant::now());
    }
    bump();
    rt::handle().spawn(async move {
        // Only an answer for this very account counts (a failed read changes nothing).
        let channel = fetch_channel(slug).await.filter(|c| owner_of(c) == Some(user));
        let present = channel.map(|c| {
            let bio = c.user.and_then(|u| u.bio).unwrap_or_default();
            m.check_own_bio(&bio)
        });
        let mut st = state();
        st.own_bio_busy = false;
        if present.is_some() {
            st.own_bio = present;
        }
        drop(st);
        bump();
    });
}

/// A Kick name → their KCIKTV identity, if they turned encrypted messages on (run on the tokio runtime).
pub async fn find(name: String) -> Lookup {
    let Some(m) = running() else {
        return Lookup::Off;
    };
    let Some(channel) = fetch_channel(slug_of(&name)).await else {
        return Lookup::NoUser;
    };
    let Some(user) = owner_of(&channel) else {
        return Lookup::NoUser;
    };
    if account().is_some_and(|(me, _)| me == user) {
        return Lookup::NoUser;
    }
    let shown = channel.username().to_string();
    remember_avatar(&shown, channel.effective_profile_pic_url());
    let bio = channel.user.as_ref().and_then(|u| u.bio.clone());
    match m.find_kick_user(user, bio).await {
        KickLookup::Found(c) => Lookup::Found(c),
        KickLookup::Unproven => Lookup::NotProven(shown),
        KickLookup::Missing => Lookup::NotFound(shown),
    }
}

/// An error of [`import`] / [`export`] as the user reads it.
pub fn key_error_text(e: &MessengerError) -> gpui::SharedString {
    use crate::system::i18n::t;
    match e {
        MessengerError::WrongPassword => t("secure_key_wrong_password"),
        MessengerError::NotAKey | MessengerError::InvalidKey => t("secure_key_not_a_key"),
        MessengerError::OtherKickAccount => t("secure_key_other_account"),
        MessengerError::TooManyDevices => t("secure_too_many_devices"),
        _ => t("secure_key_failed"),
    }
}

// ---- time ----

fn local(at: u64) -> Option<chrono::DateTime<chrono::Local>> {
    use chrono::TimeZone;
    chrono::Local.timestamp_opt(at as i64, 0).single()
}

/// The time of day (`14:05`).
pub fn clock(at: u64) -> String {
    local(at)
        .map(|t| t.format("%H:%M").to_string())
        .unwrap_or_default()
}

/// A day (`29 Dec 2026`; numeric in other languages, chrono's month names being English only).
pub fn day(at: u64) -> String {
    let pattern = if crate::system::i18n::language() == "en" {
        "%d %b %Y"
    } else {
        "%d.%m.%Y"
    };
    local(at)
        .map(|t| t.format(pattern).to_string())
        .unwrap_or_default()
}

/// The list's time: today the time of day, otherwise the day.
pub fn short_time(at: u64) -> String {
    let (Some(then), now) = (local(at), chrono::Local::now()) else {
        return String::new();
    };
    if then.date_naive() == now.date_naive() {
        clock(at)
    } else {
        day(at)
    }
}

/// When a contact was last on screen ("just now", "5 minutes ago").
pub fn last_seen_text(at: u64) -> String {
    let now = kciktv_core::format::now_ms();
    let then = at as i64 * 1000;
    if now - then < 60_000 {
        return crate::system::i18n::t("secure_just_now").to_string();
    }
    crate::ui::cards::ago_text(kciktv_core::format::relative_time(now, then))
}

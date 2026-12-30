//! The protocol, no transport or runtime (builds for WebAssembly). An identity key signs a directory (kind 30078,
//! `i` tag `kick:<id>`) of device keys; a directory alone proves nothing, [`bio_code`] and [`safety_code`] do.
//! Messages are NIP-17 gift wraps to every device, accepted only from a device in the sender's directory.

use nostr::nips::nip44::v2::ConversationKey;
use nostr::prelude::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256, Sha512};

/// The directory's `d` tag.
pub const DIRECTORY_D: &str = "kciktv:devices";
/// The rumor tag naming the sender's identity key.
pub const FROM_TAG: &str = "kciktv-from";
/// Inside a message (encrypted): the key its receiver asks strangers for (4 digits).
pub const KEY_TAG: &str = "kciktv-key";
/// What directories and messages of this app carry, to tell them from other Nostr apps'.
pub const APP: &str = "kciktv";
/// At most this many devices in a directory (each costs a wrap per message).
pub const MAX_DEVICES: usize = 8;
/// A message longer than this (characters) is dropped (the apps' composers stop at 4000).
pub const MAX_TEXT_CHARS: usize = 8000;
/// A directory device's ML-KEM key (base64) longer than this is refused (ML-KEM-768: 1580).
pub const MAX_KEM_CHARS: usize = 1600;
/// Relays a directory may name (more are dropped).
pub const MAX_DIRECTORY_RELAYS: usize = 8;
/// How far ahead of this clock a signed time may be (directories, the inbox's `since`).
pub const MAX_SKEW: u64 = 900;
/// The largest integer JavaScript holds exactly (the extension reads the same directories).
const MAX_SAFE_INT: i64 = 9_007_199_254_740_991;

#[derive(Debug, thiserror::Error)]
pub enum ProtoError {
    #[error("nostr: {0}")]
    Nostr(String),
    #[error("invalid: {0}")]
    Invalid(&'static str),
}

impl From<nostr::error::Error> for ProtoError {
    fn from(e: nostr::error::Error) -> Self {
        ProtoError::Nostr(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, ProtoError>;

/// One device of a user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    /// Its public key (hex).
    pub pk: String,
    /// What the user named it ("Pixel 9", "Desktop").
    pub name: String,
    /// When it was added (UNIX seconds).
    pub added: u64,
    /// Its ML-KEM-768 encapsulation key (base64): wraps to it are post-quantum hybrid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kem: Option<String>,
}

/// What a directory says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Directory {
    pub v: u32,
    pub app: String,
    /// The Kick account (its user id never changes; the name can).
    pub kick_id: i64,
    pub kick_name: String,
    pub devices: Vec<Device>,
    /// Strangers need this user's message key to write (the key itself is never published).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub key: bool,
    /// The relays this user reads (wss:// only): a sender leaves their wraps there too.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relays: Vec<String>,
}

impl Directory {
    pub fn new(kick_id: i64, kick_name: impl Into<String>, devices: Vec<Device>) -> Self {
        Directory { v: 1, app: APP.into(), kick_id, kick_name: kick_name.into(), devices, key: false, relays: Vec::new() }
    }

    pub fn with_key(mut self, key: bool) -> Self {
        self.key = key;
        self
    }

    /// The relays to advertise (only public wss:// ones, at most [`MAX_DIRECTORY_RELAYS`]).
    pub fn with_relays(mut self, relays: &[String]) -> Self {
        self.relays = clean_relays(relays);
        self
    }

    pub fn device_keys(&self) -> Vec<PublicKey> {
        self.devices.iter().filter_map(|d| PublicKey::from_hex(&d.pk).ok()).collect()
    }

    pub fn has_device(&self, pk: &PublicKey) -> bool {
        let hex = pk.to_hex();
        self.devices.iter().any(|d| d.pk == hex)
    }
}

/// Public wss:// relays of a list, without repeats, at most [`MAX_DIRECTORY_RELAYS`].
pub fn clean_relays(relays: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for r in relays {
        let r = r.trim().trim_end_matches('/').to_string();
        if relay_url_ok(&r, false) && !out.iter().any(|x| x.eq_ignore_ascii_case(&r)) {
            out.push(r);
            if out.len() == MAX_DIRECTORY_RELAYS {
                break;
            }
        }
    }
    out
}

/// A directory as found on a relay: whose it is, when it was signed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub identity: PublicKey,
    pub directory: Directory,
    pub created_at: u64,
}

pub fn kick_tag(kick_id: i64) -> String {
    format!("kick:{kick_id}")
}

/// The directory, signed by the identity key.
pub fn directory_event(identity: &Keys, dir: &Directory) -> Result<Event> {
    if dir.devices.is_empty() || dir.devices.len() > MAX_DEVICES {
        return Err(ProtoError::Invalid("device count"));
    }
    let content = serde_json::to_string(dir).map_err(|_| ProtoError::Invalid("directory json"))?;
    let event = EventBuilder::new(Kind::ApplicationSpecificData, content)
        .tag(Tag::identifier(DIRECTORY_D))
        .tag(Tag::parse(["i", &kick_tag(dir.kick_id)])?)
        .tag(Tag::hashtag(APP))
        .finalize(identity)?;
    Ok(event)
}

/// A relay address fit to connect to: wss:// (ws:// only when `plain` is allowed), a host name with
/// a dot, not localhost or an IP address (a stranger's directory must not point at the local network).
pub fn relay_url_ok(url: &str, plain: bool) -> bool {
    let rest = if let Some(r) = url.strip_prefix("wss://") {
        r
    } else if let Some(r) = url.strip_prefix("ws://").filter(|_| plain) {
        r
    } else {
        return false;
    };
    if url.len() > 200 || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    if plain {
        return !rest.is_empty();
    }
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit_once('@').map(|(_, h)| h).unwrap_or(host);
    let name = match host.rsplit_once(':') {
        Some((h, port)) if port.chars().all(|c| c.is_ascii_digit()) => h,
        _ => host,
    };
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    !name.is_empty()
        && name.contains('.')
        && !name.starts_with('[')
        && name.parse::<std::net::Ipv4Addr>().is_err()
        && !name.ends_with(".localhost")
        && !name.ends_with(".local")
        && !name.ends_with(".internal")
        && !name.ends_with(".lan")
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
        // A real top-level domain (a numeric one may be read as an address: 0x7f.1).
        && name.rsplit('.').next().is_some_and(|t| t.len() >= 2 && t.starts_with(|c: char| c.is_ascii_alphabetic()))
}

/// A Kick username as Kick allows them: 2 to 25 ASCII letters, digits or underscores.
pub fn kick_name_ok(name: &str) -> bool {
    (2..=25).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// A directory event read back, checked: signature, kind, tag, the Kick account in the tag being
/// the one in the content, the device keys valid.
pub fn parse_directory(event: &Event) -> Option<Profile> {
    parse_directory_at(event, Timestamp::now().as_secs())
}

/// [`parse_directory`] against the clock `now` (UNIX seconds).
pub fn parse_directory_at(event: &Event, now: u64) -> Option<Profile> {
    if event.kind != Kind::ApplicationSpecificData || event.verify().is_err() {
        return None;
    }
    // Dated far ahead it would outrank every later directory of theirs.
    if event.created_at.as_secs() > now.saturating_add(MAX_SKEW) {
        return None;
    }
    if event.tags.identifier().as_deref() != Some(DIRECTORY_D) {
        return None;
    }
    let mut dir: Directory = serde_json::from_str(&event.content).ok()?;
    // Relays it names that are not public wss:// ones are dropped (a directory can't send anyone to the local network).
    if dir.relays.len() > 4 * MAX_DIRECTORY_RELAYS {
        return None;
    }
    dir.relays = clean_relays(&dir.relays);
    if dir.app != APP || dir.devices.is_empty() || dir.devices.len() > MAX_DEVICES {
        return None;
    }
    if dir.kick_id <= 0 || dir.kick_id > MAX_SAFE_INT || !kick_name_ok(&dir.kick_name) {
        return None;
    }
    if dir.devices.iter().any(|d| d.kem.as_ref().is_some_and(|k| k.len() > MAX_KEM_CHARS)) {
        return None;
    }
    let tagged = kick_tag(dir.kick_id);
    let has_tag = event.tags.iter().any(|t| {
        let s = t.as_slice();
        s.len() >= 2 && s[0] == "i" && s[1] == tagged
    });
    if !has_tag || dir.devices.iter().any(|d| PublicKey::from_hex(&d.pk).is_err()) {
        return None;
    }
    Some(Profile { identity: event.pubkey, directory: dir, created_at: event.created_at.as_secs() })
}

pub fn directory_filter_by_kick(kick_id: i64) -> Filter {
    Filter::new()
        .kind(Kind::ApplicationSpecificData)
        .identifier(DIRECTORY_D)
        .custom_tag(SingleLetterTag::from_char('i').expect("i"), kick_tag(kick_id))
}

pub fn directory_filter_by_identity(identities: impl IntoIterator<Item = PublicKey>) -> Filter {
    Filter::new().kind(Kind::ApplicationSpecificData).identifier(DIRECTORY_D).authors(identities)
}

/// A filter for the wraps sent to a device since a time (wraps are dated up to two days back).
pub fn inbox_filter(device: PublicKey, since: u64) -> Filter {
    let mut f = Filter::new().kind(Kind::GiftWrap).pubkey(device);
    if since > 0 {
        f = f.since(Timestamp::from_secs(since.saturating_sub(2 * 24 * 3600 + 600)));
    }
    f
}

/// A message sealed for every device it goes to.
pub struct Outgoing {
    /// The rumor's id: the message's id on every device.
    pub id: String,
    pub created_at: u64,
    /// One wrap per receiving device: (that device, the wrap).
    pub wraps: Vec<(PublicKey, Event)>,
}

/// A message opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Incoming {
    pub id: String,
    pub created_at: u64,
    /// The device that wrote it (checked against its identity's directory by the caller).
    pub sender_device: PublicKey,
    pub sender_identity: PublicKey,
    /// Who it is addressed to (an identity).
    pub to: PublicKey,
    pub text: String,
    pub reply_to: Option<String>,
    /// The receiver's message key, as the sender gave it (strangers need it when it is asked).
    pub key: Option<String>,
}

/// Seals `text` from this device (of `me`) to `peer`, for each of `recipients` (the peer's devices
/// and the sender's other devices).
pub fn seal_message(
    device: &Keys,
    me: &PublicKey,
    peer: &PublicKey,
    text: &str,
    reply_to: Option<&str>,
    recipients: &[To],
) -> Result<Outgoing> {
    seal_message_keyed(device, me, peer, text, reply_to, None, recipients)
}

/// [`seal_message`] carrying the receiver's message key (inside, encrypted).
pub fn seal_message_keyed(
    device: &Keys,
    me: &PublicKey,
    peer: &PublicKey,
    text: &str,
    reply_to: Option<&str>,
    key: Option<&str>,
    recipients: &[To],
) -> Result<Outgoing> {
    let mut builder = EventBuilder::new(Kind::PrivateDirectMessage, text)
        .tag(Tag::public_key(*peer))
        .tag(Tag::parse([FROM_TAG, &me.to_hex()])?);
    if let Some(r) = reply_to {
        builder = builder.tag(Tag::parse(["e", r])?);
    }
    if let Some(k) = key {
        builder = builder.tag(Tag::parse([KEY_TAG, k])?);
    }
    let mut rumor = builder.finalize_unsigned(device.public_key());
    rumor.ensure_id();
    let id = rumor.id.map(|i| i.to_hex()).ok_or(ProtoError::Invalid("rumor id"))?;
    let created_at = rumor.created_at.as_secs();
    let mut wraps = Vec::with_capacity(recipients.len());
    for r in recipients {
        wraps.push((r.pk, wrap(device, &rumor, r, Kind::GiftWrap, Some(EXPIRE_MESSAGE))?));
    }
    Ok(Outgoing { id, created_at, wraps })
}

/// Opens a wrap sent to this device.
pub fn open_message(device: &Keys, kems: &[KemSecret], wrap: &Event) -> Result<Incoming> {
    let (sender, rumor) = unwrap(device, kems, wrap)?;
    message_from_rumor(sender, rumor)
}

/// A gift wrap for this device → (the device that sealed it, the rumor inside).
pub fn unwrap(device: &Keys, kems: &[KemSecret], wrap: &Event) -> Result<(PublicKey, UnsignedEvent)> {
    if wrap.kind != Kind::GiftWrap {
        return Err(ProtoError::Invalid("not a gift wrap"));
    }
    open_wrap(device, kems, wrap)
}

/// The `kciktv-from`, `p` and `e` tags of a rumor.
fn route(rumor: &UnsignedEvent) -> (Option<PublicKey>, Option<PublicKey>, Option<String>) {
    let mut from = None;
    let mut to = None;
    let mut reply_to = None;
    for t in rumor.tags.iter() {
        let s = t.as_slice();
        if s.len() < 2 {
            continue;
        }
        match s[0].as_str() {
            FROM_TAG => from = PublicKey::from_hex(&s[1]).ok(),
            "p" if to.is_none() => to = PublicKey::from_hex(&s[1]).ok(),
            "e" => reply_to = Some(s[1].clone()),
            _ => {}
        }
    }
    (from, to, reply_to)
}

pub fn message_from_rumor(sender: PublicKey, rumor: UnsignedEvent) -> Result<Incoming> {
    if rumor.kind != Kind::PrivateDirectMessage {
        return Err(ProtoError::Invalid("not a message"));
    }
    if rumor.content.chars().count() > MAX_TEXT_CHARS {
        return Err(ProtoError::Invalid("message too long"));
    }
    let (from, to, reply_to) = route(&rumor);
    let key = rumor.tags.iter().find_map(|t| {
        let s = t.as_slice();
        (s.len() >= 2 && s[0] == KEY_TAG).then(|| s[1].clone())
    });
    let mut rumor = rumor;
    rumor.ensure_id();
    Ok(Incoming {
        id: rumor.id.map(|i| i.to_hex()).unwrap_or_default(),
        created_at: rumor.created_at.as_secs(),
        sender_device: sender,
        sender_identity: from.ok_or(ProtoError::Invalid("no sender identity"))?,
        to: to.ok_or(ProtoError::Invalid("no receiver"))?,
        text: rumor.content,
        reply_to,
        key,
    })
}

/// A control rumor's kind: what the apps say to each other that isn't a message to show.
pub const KIND_CONTROL: u16 = 7079;

/// What a control says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Control {
    /// The user is on screen (or not). `seen`: when they last were (UNIX seconds, 0 = unknown).
    /// `ask`: "I have your chat open: answer, and tell me when this changes (for a few minutes)".
    Presence {
        online: bool,
        #[serde(default)]
        seen: u64,
        #[serde(default)]
        ask: bool,
    },
    /// Messages (ids) arrived on a device of the sender's peer, or were read there (`read`). Sent to
    /// the peer's devices and to the sender's own others (which then count them read too).
    Receipt {
        #[serde(default)]
        read: bool,
        ids: Vec<String>,
    },
    /// A linked device's ML-KEM key (base64), to the identity's other devices: one that holds the
    /// identity puts it in the directory.
    DeviceKem { kem: String },
    /// Where to wake the sending device (a UnifiedPush endpoint), to the peer's devices; none: stop.
    /// Only those the user lets write get it, so no one else can wake the phone.
    Push {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        url: Option<String>,
    },
    /// To a stranger whose message carried no (or a wrong) message key: it was dropped (`id`), and
    /// how many tries they have left (0: no more; they are ignored from now on, silently).
    KeyRejected { id: String, left: u8 },
    /// Who may write to me and my message key, to my other devices (the newest `at` wins), so
    /// every device lets in and drops the same.
    Privacy {
        /// "everyone", "kick", "contacts" or "nobody".
        policy: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key: Option<String>,
        /// Who I blocked (identities, hex).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        blocked: Vec<String>,
        #[serde(default)]
        at: u64,
    },
}

/// Whether a push endpoint is one to POST to: https, no spaces, not too long, and a public host name
/// (no IP literal, localhost, single label or local-network suffix: a contact can't aim the POST inside
/// the network).
pub fn push_url_ok(url: &str) -> bool {
    if url.len() > 1024 || !url.starts_with("https://") || url.len() <= 9 || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let rest = &url["https://".len()..];
    let authority = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    if authority.contains('@') || authority.starts_with('[') {
        return false;
    }
    let host = match authority.rsplit_once(':') {
        Some((h, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => h,
        Some(_) => return false,
        None => authority,
    };
    let host = host.strip_suffix('.').unwrap_or(host).to_ascii_lowercase();
    if host.is_empty() || !host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.') {
        return false;
    }
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 || labels.iter().any(|l| l.is_empty()) {
        return false;
    }
    // A numeric last label is an IPv4 literal in some form (no top-level domain is all digits).
    if labels.last().is_some_and(|l| l.bytes().all(|b| b.is_ascii_digit())) {
        return false;
    }
    const LOCAL: &[&str] = &["localhost", "local", "lan", "internal", "home.arpa"];
    !LOCAL.iter().any(|s| host == *s || host.ends_with(&format!(".{s}")))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncomingControl {
    pub created_at: u64,
    pub sender_device: PublicKey,
    pub sender_identity: PublicKey,
    pub to: PublicKey,
    pub control: Control,
}

pub fn seal_control(device: &Keys, me: &PublicKey, peer: &PublicKey, control: &Control, recipients: &[To]) -> Result<Vec<(PublicKey, Event)>> {
    let content = serde_json::to_string(control).map_err(|_| ProtoError::Invalid("control json"))?;
    let rumor = EventBuilder::new(Kind::Custom(KIND_CONTROL), content)
        .tag(Tag::public_key(*peer))
        .tag(Tag::parse([FROM_TAG, &me.to_hex()])?)
        .finalize_unsigned(device.public_key());
    let mut out = Vec::with_capacity(recipients.len());
    for r in recipients {
        out.push((r.pk, wrap(device, &rumor, r, Kind::GiftWrap, Some(EXPIRE_CONTROL))?));
    }
    Ok(out)
}

pub fn control_from_rumor(sender: PublicKey, rumor: UnsignedEvent) -> Result<IncomingControl> {
    if rumor.kind != Kind::Custom(KIND_CONTROL) {
        return Err(ProtoError::Invalid("not a control"));
    }
    let (from, to, _) = route(&rumor);
    let control: Control = serde_json::from_str(&rumor.content).map_err(|_| ProtoError::Invalid("control json"))?;
    Ok(IncomingControl {
        created_at: rumor.created_at.as_secs(),
        sender_device: sender,
        sender_identity: from.ok_or(ProtoError::Invalid("no sender identity"))?,
        to: to.ok_or(ProtoError::Invalid("no receiver"))?,
        control,
    })
}

/// The safety code of two identities, the same on both sides: 60 digits in 12 groups of 5.
/// Compared out of band, it proves no one sits between.
pub fn safety_code(a: &PublicKey, b: &PublicKey) -> String {
    let (x, y) = if a.to_hex() <= b.to_hex() { (a, b) } else { (b, a) };
    let mut digest = [0u8; 64];
    digest.copy_from_slice(&Sha512::digest([&b"kciktv-safety-v1"[..], x.as_bytes(), y.as_bytes()].concat()));
    // Iterated, so a brute-forced look-alike code costs more.
    for _ in 0..4096 {
        let next = Sha512::digest(digest);
        digest.copy_from_slice(&next);
    }
    let mut out = String::with_capacity(72);
    for i in 0..12 {
        let chunk = &digest[i * 5..i * 5 + 5];
        let n = chunk.iter().fold(0u64, |acc, b| (acc << 8) | *b as u64) % 100_000;
        if i > 0 {
            out.push(' ');
        }
        out.push_str(&format!("{n:05}"));
    }
    out
}

const BIO_ALPHABET: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";
/// A bio code's length: 16 characters, 80 bits (a look-alike key is out of reach).
pub const BIO_CODE_LEN: usize = 16;

/// The code a user puts in their Kick bio to prove the account: 16 plain lowercase characters (nothing
/// names the app) bound to the identity key and the Kick account, so a copy proves nothing elsewhere.
pub fn bio_code(identity: &PublicKey, kick_id: i64) -> String {
    let d = Sha256::digest([&b"kick-bio-v1"[..], identity.as_bytes(), &kick_id.to_be_bytes()].concat());
    // 80 bits: 10 bytes, 5 bits a character.
    let mut bits: u128 = 0;
    for b in &d[..10] {
        bits = (bits << 8) | *b as u128;
    }
    (0..BIO_CODE_LEN).map(|i| BIO_ALPHABET[((bits >> (75 - 5 * i)) & 31) as usize] as char).collect()
}

/// Whether a bio carries the code (anywhere, in any case, spaces or dashes in between allowed).
pub fn bio_has_code(bio: &str, code: &str) -> bool {
    let clean: String = bio.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect();
    code.len() == BIO_CODE_LEN && clean.contains(code)
}

/// Presence goes in an *ephemeral* gift wrap: relays pass it to whoever listens and keep nothing.
pub const KIND_EPHEMERAL_WRAP: u16 = 21059;

/// A presence control, wrapped for each of `recipients` as [`KIND_EPHEMERAL_WRAP`] (sealed like a
/// message: only the receiving device can read it, and who sent it is inside).
pub fn seal_presence(device: &Keys, me: &PublicKey, peer: &PublicKey, presence: &Control, recipients: &[To]) -> Result<Vec<(PublicKey, Event)>> {
    let content = serde_json::to_string(presence).map_err(|_| ProtoError::Invalid("control json"))?;
    let rumor = EventBuilder::new(Kind::Custom(KIND_CONTROL), content)
        .tag(Tag::public_key(*peer))
        .tag(Tag::parse([FROM_TAG, &me.to_hex()])?)
        .finalize_unsigned(device.public_key());
    let mut out = Vec::with_capacity(recipients.len());
    for r in recipients {
        out.push((r.pk, wrap(device, &rumor, r, Kind::Custom(KIND_EPHEMERAL_WRAP), None)?));
    }
    Ok(out)
}

/// An ephemeral wrap for this device → (the device that sealed it, the rumor).
pub fn unwrap_ephemeral(device: &Keys, kems: &[KemSecret], wrap: &Event) -> Result<(PublicKey, UnsignedEvent)> {
    if wrap.kind != Kind::Custom(KIND_EPHEMERAL_WRAP) {
        return Err(ProtoError::Invalid("not an ephemeral wrap"));
    }
    open_wrap(device, kems, wrap)
}

/// A link grant's rumor kind (only ever inside a gift wrap, never published bare).
pub const KIND_LINK: u16 = 7078;
pub const LINK_TAG: &str = "kciktv-link";
pub const LINK_PREFIX: &str = "kciktv-link:1:";
/// A grant's JSON stays under this: encrypted twice (seal, then wrap), the wrap stays well inside
/// NIP-44's 64 KiB and the relays' event size limits.
pub const GRANT_BUDGET: usize = 24_000;
/// At most this many grants for one link (older history is left behind).
pub const GRANT_PARTS: usize = 8;

/// What a new device (the browser extension, a desktop) shows as a QR code:
/// `kciktv-link:1:<device key>:<secret>:<name>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkOffer {
    pub device: PublicKey,
    /// 16 random bytes (hex): a grant carrying it came from whoever scanned the code.
    pub secret: String,
    pub name: String,
}

pub fn link_offer(device: &PublicKey, secret: &str, name: &str) -> String {
    let clean: String = name.chars().filter(|c| c.is_ascii() && !c.is_ascii_control() && *c != ':').take(40).collect();
    let clean = clean.trim();
    format!("{LINK_PREFIX}{}:{secret}:{}", device.to_hex(), if clean.is_empty() { "Browser" } else { clean })
}

pub fn parse_link_offer(s: &str) -> Option<LinkOffer> {
    let rest = s.trim().strip_prefix(LINK_PREFIX)?;
    let mut parts = rest.splitn(3, ':');
    let pk = parts.next()?;
    let secret = parts.next()?;
    let name = parts.next().unwrap_or("").trim();
    if pk.len() != 64 || secret.len() != 32 || !secret.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()) {
        return None;
    }
    Some(LinkOffer {
        device: PublicKey::from_hex(pk).ok()?,
        secret: secret.to_string(),
        name: if name.is_empty() { "Browser".into() } else { name.chars().take(40).collect() },
    })
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrantContact {
    pub identity: String,
    pub kick_id: i64,
    pub kick_name: String,
    pub devices: Vec<String>,
    #[serde(default)]
    pub verified: bool,
    #[serde(default)]
    pub kick_verified: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrantMessage {
    pub id: String,
    pub mine: bool,
    pub text: String,
    pub at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrantConversation {
    pub peer: String,
    pub messages: Vec<GrantMessage>,
}

/// What the phone hands a device it links: who "I" am, the contacts, and the history (in parts).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkGrant {
    pub v: u32,
    pub identity: String,
    pub kick_id: i64,
    pub kick_name: String,
    #[serde(default)]
    pub contacts: Vec<GrantContact>,
    #[serde(default)]
    pub history: Vec<GrantConversation>,
    #[serde(default)]
    pub part: u32,
    #[serde(default = "one")]
    pub parts: u32,
}

fn one() -> u32 {
    1
}

/// The grants for one link: contacts first, then the history (messages oldest first), each under
/// [`GRANT_BUDGET`]; the newest are kept when it doesn't all fit.
pub fn link_grants(base: &LinkGrant, history: Vec<GrantConversation>) -> Vec<LinkGrant> {
    let size = |g: &LinkGrant| serde_json::to_string(g).map(|s| s.len()).unwrap_or(usize::MAX);
    let mut parts = vec![LinkGrant { v: 1, history: Vec::new(), part: 0, parts: 1, ..base.clone() }];
    let empty = |base: &LinkGrant| LinkGrant {
        v: 1,
        identity: base.identity.clone(),
        kick_id: base.kick_id,
        kick_name: base.kick_name.clone(),
        ..Default::default()
    };
    'conv: for conv in history {
        // Newest first, so a cut drops the oldest.
        let mut msgs = conv.messages;
        msgs.reverse();
        let mut taken: Vec<GrantMessage> = Vec::new();
        for m in msgs {
            taken.push(m);
            let cur = parts.last_mut().unwrap();
            cur.history.push(GrantConversation { peer: conv.peer.clone(), messages: taken.iter().rev().cloned().collect() });
            let fits = size(cur) <= GRANT_BUDGET;
            cur.history.pop();
            if !fits {
                let last = taken.pop().unwrap();
                if !taken.is_empty() {
                    let cur = parts.last_mut().unwrap();
                    cur.history.push(GrantConversation { peer: conv.peer.clone(), messages: taken.iter().rev().cloned().collect() });
                }
                if parts.len() >= GRANT_PARTS {
                    break 'conv;
                }
                parts.push(empty(base));
                taken = vec![last];
            }
        }
        if !taken.is_empty() {
            let cur = parts.last_mut().unwrap();
            cur.history.push(GrantConversation { peer: conv.peer.clone(), messages: taken.into_iter().rev().collect() });
        }
    }
    let n = parts.len() as u32;
    for (i, p) in parts.iter_mut().enumerate() {
        p.part = i as u32;
        p.parts = n;
    }
    parts
}

/// One grant, sealed by this device for the new one.
pub fn seal_link_grant(device: &Keys, to: &To, secret: &str, grant: &LinkGrant) -> Result<Event> {
    let content = serde_json::to_string(grant).map_err(|_| ProtoError::Invalid("grant json"))?;
    let rumor = EventBuilder::new(Kind::Custom(KIND_LINK), content)
        .tag(Tag::public_key(to.pk))
        .tag(Tag::parse([LINK_TAG, secret])?)
        .finalize_unsigned(device.public_key());
    wrap(device, &rumor, to, Kind::GiftWrap, Some(EXPIRE_LINK))
}

/// A grant for this device, when it carries our offer's `secret` → (the device that sent it, the grant).
pub fn open_link_grant(device: &Keys, kems: &[KemSecret], wrap: &Event, secret: &str) -> Result<(PublicKey, LinkGrant)> {
    let (sender, rumor) = unwrap(device, kems, wrap)?;
    Ok((sender, link_grant_from_rumor(&rumor, secret)?))
}

/// A grant already unwrapped, when it carries our offer's `secret`.
pub fn link_grant_from_rumor(rumor: &UnsignedEvent, secret: &str) -> Result<LinkGrant> {
    if rumor.kind != Kind::Custom(KIND_LINK) {
        return Err(ProtoError::Invalid("not a link grant"));
    }
    let ours = rumor.tags.iter().any(|t| {
        let s = t.as_slice();
        s.len() >= 2 && s[0] == LINK_TAG && s[1] == secret
    });
    if !ours {
        return Err(ProtoError::Invalid("another link's grant"));
    }
    let g: LinkGrant = serde_json::from_str(&rumor.content).map_err(|_| ProtoError::Invalid("grant json"))?;
    if g.v != 1 || PublicKey::from_hex(&g.identity).is_err() {
        return Err(ProtoError::Invalid("grant"));
    }
    Ok(g)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(k: &Keys, name: &str) -> Device {
        Device { pk: k.public_key().to_hex(), name: name.into(), added: 1, kem: None }
    }

    #[test]
    fn directory_roundtrip_and_forgery() {
        let id = Keys::generate();
        let d1 = Keys::generate();
        let dir = Directory::new(123, "berk", vec![dev(&d1, "phone")]);
        let ev = directory_event(&id, &dir).unwrap();
        let p = parse_directory(&ev).unwrap();
        assert_eq!(p.identity, id.public_key());
        assert_eq!(p.directory, dir);
        // Content naming another account than its tag: refused.
        let mut bad = dir.clone();
        bad.kick_id = 999;
        let content = serde_json::to_string(&bad).unwrap();
        let forged = EventBuilder::new(Kind::ApplicationSpecificData, content)
            .tag(Tag::identifier(DIRECTORY_D))
            .tag(Tag::parse(["i", "kick:123"]).unwrap())
            .finalize(&id)
            .unwrap();
        assert!(parse_directory(&forged).is_none());
    }

    #[test]
    fn message_to_every_device() {
        let (ali_id, ali_phone, ali_pc) = (Keys::generate(), Keys::generate(), Keys::generate());
        let (berk_id, berk_phone) = (Keys::generate(), Keys::generate());
        let out = seal_message(
            &ali_phone,
            &ali_id.public_key(),
            &berk_id.public_key(),
            "selam",
            None,
            &[berk_phone.public_key().into(), ali_pc.public_key().into()],
        )
        .unwrap();
        assert_eq!(out.wraps.len(), 2);
        for (who, wrap) in &out.wraps {
            // The relay sees only the receiving device, never the sender.
            assert_ne!(wrap.pubkey, ali_phone.public_key());
            assert_ne!(wrap.pubkey, ali_id.public_key());
            let keys = if *who == berk_phone.public_key() { &berk_phone } else { &ali_pc };
            let m = open_message(keys, &[], wrap).unwrap();
            assert_eq!(m.id, out.id);
            assert_eq!(m.text, "selam");
            assert_eq!(m.sender_device, ali_phone.public_key());
            assert_eq!(m.sender_identity, ali_id.public_key());
            assert_eq!(m.to, berk_id.public_key());
        }
        // Another device can't open it.
        assert!(open_message(&Keys::generate(), &[], &out.wraps[0].1).is_err());
    }

    #[test]
    fn codes() {
        let (a, b) = (Keys::generate().public_key(), Keys::generate().public_key());
        assert_eq!(safety_code(&a, &b), safety_code(&b, &a));
        assert_eq!(safety_code(&a, &b).len(), 71);
        let code = bio_code(&a, 42);
        assert_eq!(code.len(), BIO_CODE_LEN);
        assert_ne!(code, bio_code(&a, 43));
        assert_ne!(code, bio_code(&b, 42));
        let upper = code.to_uppercase();
        assert!(bio_has_code(&format!("streamer 🎮 | {}-{} | links", &upper[..8], &upper[8..]), &code));
        assert!(!bio_has_code("nothing here", &code));
    }

    #[test]
    fn link_offer_and_grants() {
        let new_dev = Keys::generate();
        let phone = Keys::generate();
        let offer = link_offer(&new_dev.public_key(), "00112233445566778899aabbccddeeff", "Chrome (Windows)");
        let o = parse_link_offer(&offer).unwrap();
        assert_eq!(o.device, new_dev.public_key());
        assert_eq!(o.name, "Chrome (Windows)");
        assert!(parse_link_offer("kciktv-link:1:zz:00:x").is_none());

        let base = LinkGrant { v: 1, identity: Keys::generate().public_key().to_hex(), kick_id: 7, kick_name: "ali".into(), contacts: vec![], ..Default::default() };
        let msgs: Vec<GrantMessage> = (0..900)
            .map(|i| GrantMessage { id: format!("{i:064x}"), mine: i % 2 == 0, text: "x".repeat(60), at: i, reply_to: None })
            .collect();
        let parts = link_grants(&base, vec![GrantConversation { peer: "p".into(), messages: msgs }]);
        assert!(parts.len() > 1);
        assert!(parts.iter().all(|p| serde_json::to_string(p).unwrap().len() <= GRANT_BUDGET));
        assert!(parts.iter().all(|p| p.parts == parts.len() as u32));
        // The newest message made it, oldest first inside each part.
        let all: Vec<u64> = parts.iter().flat_map(|p| p.history.iter().flat_map(|c| c.messages.iter().map(|m| m.at))).collect();
        assert!(all.contains(&899));

        let wrap = seal_link_grant(&phone, &new_dev.public_key().into(), &o.secret, &parts[0]).unwrap();
        let (from, g) = open_link_grant(&new_dev, &[], &wrap, &o.secret).unwrap();
        assert_eq!(from, phone.public_key());
        assert_eq!(g, parts[0]);
        assert!(open_link_grant(&new_dev, &[], &wrap, "ffffffffffffffffffffffffffffffff").is_err());
    }

    #[test]
    fn presence_roundtrip() {
        let (me, dev, peer, peer_dev) = (Keys::generate(), Keys::generate(), Keys::generate(), Keys::generate());
        let p = Control::Presence { online: true, seen: 1_700_000_000, ask: true };
        let wraps = seal_presence(&dev, &me.public_key(), &peer.public_key(), &p, &[peer_dev.public_key().into()]).unwrap();
        assert_eq!(wraps[0].1.kind, Kind::Custom(KIND_EPHEMERAL_WRAP));
        assert_ne!(wraps[0].1.pubkey, dev.public_key());
        let (sender, rumor) = unwrap_ephemeral(&peer_dev, &[], &wraps[0].1).unwrap();
        assert!(message_from_rumor(sender, rumor.clone()).is_err());
        let got = control_from_rumor(sender, rumor).unwrap();
        assert_eq!(got.control, p);
        assert_eq!(got.sender_identity, me.public_key());
        assert_eq!(got.sender_device, dev.public_key());
        assert!(unwrap_ephemeral(&Keys::generate(), &[], &wraps[0].1).is_err());
    }

    #[test]
    fn push_url_hosts() {
        for ok in ["https://ntfy.sh/upABC", "https://push.example.com:8443/x?y=1", "https://ntfy.example./a"] {
            assert!(push_url_ok(ok), "{ok}");
        }
        for bad in [
            "http://ntfy.sh/x",
            "https://127.0.0.1/x",
            "https://10.0.0.1:443/x",
            "https://[::1]/x",
            "https://[fe80::1]:80/x",
            "https://localhost/x",
            "https://api.localhost/x",
            "https://router/x",
            "https://printer.local/x",
            "https://nas.lan/x",
            "https://svc.internal/x",
            "https://box.home.arpa/x",
            "https://user@ntfy.sh/x",
            "https://ntfy.sh:/x",
            "https://2130706433/x",
            "https://0x7f.1/x",
            "https://a..b/x",
            "https:// ntfy.sh/x",
        ] {
            assert!(!push_url_ok(bad), "{bad}");
        }
    }

    #[test]
    fn relay_urls() {
        assert!(relay_url_ok("wss://nos.lol", false));
        assert!(relay_url_ok("wss://relay.example.com:7447/path", false));
        for bad in [
            "ws://nos.lol",
            "https://nos.lol",
            "wss://localhost",
            "wss://127.0.0.1",
            "wss://192.168.0.10:8080",
            "wss://[::1]",
            "wss://router.lan",
            "wss://printer.local",
            "wss://x.localhost",
            "wss://user@10.0.0.1",
            "wss://",
            "wss://no dot",
            "wss://0x7f.1",
            "wss://10.0.0.1.",
        ] {
            assert!(!relay_url_ok(bad, false), "{bad}");
        }
        assert!(relay_url_ok("ws://127.0.0.1:7000", true));
        assert!(!relay_url_ok("http://x.y", true));
    }

    #[test]
    fn directory_relays() {
        let id = Keys::generate();
        let d1 = Keys::generate();
        let mut dir = Directory::new(5, "ok", vec![dev(&d1, "p")]);
        let sign = |dir: &Directory| parse_directory(&directory_event(&id, dir).unwrap());
        // Without relays: the field is left out (old clients read it as before).
        assert!(!serde_json::to_string(&dir).unwrap().contains("relays"));
        dir.relays = vec!["wss://nos.lol/".into(), "wss://nos.lol".into(), "wss://192.168.1.1".into(), "ws://a.b".into(), "wss://relay.x.org".into()];
        let p = sign(&dir).unwrap();
        assert_eq!(p.directory.relays, vec!["wss://nos.lol".to_string(), "wss://relay.x.org".to_string()]);
        dir.relays = (0..20).map(|i| format!("wss://r{i}.example.org")).collect();
        assert_eq!(sign(&dir).unwrap().directory.relays.len(), MAX_DIRECTORY_RELAYS);
        dir.relays = (0..40).map(|i| format!("wss://r{i}.example.org")).collect();
        assert!(sign(&dir).is_none());
        let with = Directory::new(5, "ok", vec![dev(&d1, "p")]).with_relays(&["wss://nos.lol".into(), "wss://localhost".into()]);
        assert_eq!(with.relays, vec!["wss://nos.lol".to_string()]);
    }

    #[test]
    fn directory_fields_checked() {
        let id = Keys::generate();
        let d1 = Keys::generate();
        let sign = |dir: &Directory| parse_directory(&directory_event(&id, dir).unwrap());
        assert!(sign(&Directory::new(5, "ok_name1", vec![dev(&d1, "p")])).is_some());
        assert!(sign(&Directory::new(5, "bad name", vec![dev(&d1, "p")])).is_none());
        assert!(sign(&Directory::new(5, "x", vec![dev(&d1, "p")])).is_none());
        assert!(sign(&Directory::new(5, "a".repeat(26), vec![dev(&d1, "p")])).is_none());
        assert!(sign(&Directory::new(-5, "ok", vec![dev(&d1, "p")])).is_none());
        assert!(sign(&Directory::new(MAX_SAFE_INT + 1, "ok", vec![dev(&d1, "p")])).is_none());
        let mut long_kem = dev(&d1, "p");
        long_kem.kem = Some("A".repeat(MAX_KEM_CHARS + 1));
        assert!(sign(&Directory::new(5, "ok", vec![long_kem])).is_none());
        // Dated ahead of the clock: refused.
        let dir = Directory::new(5, "ok", vec![dev(&d1, "p")]);
        let ev = EventBuilder::new(Kind::ApplicationSpecificData, serde_json::to_string(&dir).unwrap())
            .tag(Tag::identifier(DIRECTORY_D))
            .tag(Tag::parse(["i", &kick_tag(5)]).unwrap())
            .custom_created_at(Timestamp::from_secs(Timestamp::now().as_secs() + 3600))
            .finalize(&id)
            .unwrap();
        assert!(parse_directory(&ev).is_none());
        assert!(parse_directory_at(&ev, Timestamp::now().as_secs() + 3600).is_some());
    }

    #[test]
    fn oversize_message_dropped() {
        let (me, dev_k, peer, peer_dev) = (Keys::generate(), Keys::generate(), Keys::generate(), Keys::generate());
        let ok = seal_message(&dev_k, &me.public_key(), &peer.public_key(), &"ç".repeat(MAX_TEXT_CHARS), None, &[peer_dev.public_key().into()]).unwrap();
        assert!(open_message(&peer_dev, &[], &ok.wraps[0].1).is_ok());
        let big = seal_message(&dev_k, &me.public_key(), &peer.public_key(), &"x".repeat(MAX_TEXT_CHARS + 1), None, &[peer_dev.public_key().into()]).unwrap();
        assert!(open_message(&peer_dev, &[], &big.wraps[0].1).is_err());
    }
}

/// The identity key, encrypted with a password (NIP-49: scrypt, XChaCha20-Poly1305), as text or a QR.
pub const KEY_PREFIX: &str = "kciktv-key:1:";

/// The identity, sealed under `password`, to take to another device.
pub fn export_key(identity: &Keys, password: &str) -> Result<String> {
    use nostr::nips::nip49::{EncryptedSecretKey, KeySecurity};
    let enc = EncryptedSecretKey::new(identity.secret_key(), password, 16, KeySecurity::Unknown).map_err(|e| ProtoError::Nostr(e.to_string()))?;
    Ok(format!("{KEY_PREFIX}{}", enc.to_bech32().map_err(|e| ProtoError::Nostr(e.to_string()))?))
}

/// An exported identity opened with its password (a bare `ncryptsec1…` works too).
pub fn import_key(text: &str, password: &str) -> Result<Keys> {
    use nostr::nips::nip49::EncryptedSecretKey;
    let t = text.trim();
    let t = t.strip_prefix(KEY_PREFIX).unwrap_or(t);
    let enc = EncryptedSecretKey::from_bech32(t).map_err(|_| ProtoError::Invalid("not an exported key"))?;
    let sk = enc.decrypt(password).map_err(|_| ProtoError::Invalid("wrong password"))?;
    Ok(Keys::new(sk))
}

#[cfg(test)]
mod key_tests {
    use super::*;

    #[test]
    fn key_roundtrip() {
        let k = Keys::generate();
        let text = export_key(&k, "parola 123").unwrap();
        assert!(text.starts_with(KEY_PREFIX));
        assert_eq!(import_key(&text, "parola 123").unwrap().public_key(), k.public_key());
        assert!(import_key(&text, "yanlış").is_err());
        assert!(import_key("selam", "x").is_err());
    }
}

/// Messages stay on relays that honour NIP-40 this long; receipts and link grants less.
pub const EXPIRE_MESSAGE: u64 = 21 * 86_400;
pub const EXPIRE_CONTROL: u64 = 7 * 86_400;
pub const EXPIRE_LINK: u64 = 86_400;
/// A device makes a new ML-KEM key this often and forgets one this old (old wraps then stay shut,
/// even to its own device key: forward secrecy for what relays kept).
pub const KEM_ROTATE: u64 = 7 * 86_400;
pub const KEM_KEEP: u64 = 35 * 86_400;
const PQ_PREFIX: &str = "pq1.";
const PQ_SALT: &[u8] = b"kciktv-pq-v1";

/// A receiving device: its key, and its ML-KEM key when its directory carries one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct To {
    pub pk: PublicKey,
    pub kem: Option<String>,
}

impl From<PublicKey> for To {
    fn from(pk: PublicKey) -> Self {
        To { pk, kem: None }
    }
}

/// One of this device's ML-KEM-768 keys (its seed; the keys come from it).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KemSecret {
    /// d || z (64 bytes, hex).
    pub seed: String,
    pub created: u64,
}

type MlKem = ml_kem::MlKem768;
type Dk = <MlKem as ml_kem::KemCore>::DecapsulationKey;
type Ek = <MlKem as ml_kem::KemCore>::EncapsulationKey;

impl KemSecret {
    pub fn generate(now: u64) -> Self {
        let mut seed = [0u8; 64];
        rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut seed);
        KemSecret { seed: hex_lower(&seed), created: now }
    }

    fn keys(&self) -> Option<(Dk, Ek)> {
        let seed = unhex(&self.seed)?;
        if seed.len() != 64 {
            return None;
        }
        let d = ml_kem::B32::try_from(&seed[..32]).ok()?;
        let z = ml_kem::B32::try_from(&seed[32..]).ok()?;
        Some(<MlKem as ml_kem::KemCore>::generate_deterministic(&d, &z))
    }

    /// The encapsulation key for the directory (base64).
    pub fn public(&self) -> Option<String> {
        use base64::Engine;
        use ml_kem::EncodedSizeUser;
        let (_, ek) = self.keys()?;
        Some(base64::engine::general_purpose::STANDARD.encode(ek.as_bytes()))
    }
}

fn hex_lower(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

/// Which ML-KEM key a wrap was made for: the first 8 bytes of its encapsulation key's SHA-256.
fn kem_kid(ek: &[u8]) -> String {
    hex_lower(&Sha256::digest(ek)[..8])
}

/// The hybrid conversation key: HKDF-extract over the ECDH one and the ML-KEM shared secret, so
/// breaking either alone opens nothing.
fn hybrid_key(ck: &ConversationKey, ss: &[u8]) -> ConversationKey {
    use hmac::Mac;
    let mut mac = <hmac::Hmac<Sha256> as Mac>::new_from_slice(PQ_SALT).expect("any key length");
    mac.update(ck.as_bytes());
    mac.update(ss);
    let out: [u8; 32] = mac.finalize().into_bytes().into();
    ConversationKey::new(out)
}

fn nip44_with(key: &ConversationKey, plaintext: &str) -> Result<String> {
    use base64::Engine;
    let mut nonce = [0u8; 32];
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut nonce);
    let bytes = nostr::nips::nip44::v2::encrypt_to_bytes_with_nonce(key, plaintext.as_bytes(), nonce).map_err(|e| ProtoError::Nostr(e.to_string()))?;
    Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
}

fn nip44_open(key: &ConversationKey, payload: &str) -> Result<String> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD.decode(payload).map_err(|_| ProtoError::Invalid("payload"))?;
    let plain = nostr::nips::nip44::v2::decrypt_to_bytes(key, &bytes).map_err(|e| ProtoError::Nostr(e.to_string()))?;
    String::from_utf8(plain).map_err(|_| ProtoError::Invalid("payload"))
}

/// How far back [`tweaked_now`] may go.
const TWEAK_MAX: u64 = 2 * 86_400;

/// NIP-59 times: a little in the past, at random (thwarts timing).
fn tweaked_now() -> Timestamp {
    let mut b = [0u8; 4];
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut b);
    Timestamp::from_secs(Timestamp::now().as_secs().saturating_sub((u32::from_le_bytes(b) % TWEAK_MAX as u32) as u64))
}

/// The rumor sealed by `device` for `to`, wrapped under a one-time key (`kind`: gift wrap or the
/// ephemeral one). The wrap is hybrid (ECDH + ML-KEM-768) when `to` has an ML-KEM key.
pub fn wrap(device: &Keys, rumor: &UnsignedEvent, to: &To, kind: Kind, expire: Option<u64>) -> Result<Event> {
    use base64::Engine;
    use ml_kem::EncodedSizeUser;
    use ml_kem::kem::Encapsulate;
    let mut rumor = rumor.clone();
    rumor.ensure_id();
    let seal_content = device.nip44_encrypt(&to.pk, &rumor.as_json()).map_err(|e| ProtoError::Nostr(e.to_string()))?;
    let seal = EventBuilder::new(Kind::Seal, seal_content).custom_created_at(tweaked_now()).finalize(device)?;
    let one_time = Keys::generate();
    let ck = ConversationKey::derive(one_time.secret_key(), &to.pk).map_err(|e| ProtoError::Nostr(e.to_string()))?;
    let ek = to.kem.as_deref().and_then(|k| {
        let bytes = base64::engine::general_purpose::STANDARD.decode(k).ok()?;
        let arr = ml_kem::Encoded::<Ek>::try_from(&bytes[..]).ok()?;
        Some((Ek::from_bytes(&arr), kem_kid(&bytes)))
    });
    let content = match ek {
        Some((ek, kid)) => {
            let (ct, ss) = ek.encapsulate(&mut rand_core::OsRng).map_err(|_| ProtoError::Invalid("encapsulate"))?;
            let key = hybrid_key(&ck, &ss);
            format!("{PQ_PREFIX}{kid}.{}.{}", base64::engine::general_purpose::STANDARD.encode(&ct[..]), nip44_with(&key, &seal.as_json())?)
        }
        None => nip44_with(&ck, &seal.as_json())?,
    };
    let created_at = tweaked_now();
    let mut builder = EventBuilder::new(kind, content).tag(Tag::public_key(to.pk)).custom_created_at(created_at);
    if let Some(secs) = expire {
        // Anchored to the tweaked time so the real one doesn't show; the fixed slack keeps a wrap
        // from expiring before its full lifetime has passed.
        builder = builder.tag(Tag::expiration(created_at + secs + TWEAK_MAX));
    }
    Ok(builder.finalize(&one_time)?)
}

/// A wrap for this device opened (either kind): (the device that sealed it, the rumor inside).
fn open_wrap(device: &Keys, kems: &[KemSecret], wrap: &Event) -> Result<(PublicKey, UnsignedEvent)> {
    use base64::Engine;
    use ml_kem::EncodedSizeUser;
    use ml_kem::kem::Decapsulate;
    wrap.verify().map_err(|_| ProtoError::Invalid("wrap signature"))?;
    let ck = ConversationKey::derive(device.secret_key(), &wrap.pubkey).map_err(|e| ProtoError::Nostr(e.to_string()))?;
    let seal_json = match wrap.content.strip_prefix(PQ_PREFIX) {
        Some(rest) => {
            let mut parts = rest.splitn(3, '.');
            let (Some(kid), Some(ct), Some(payload)) = (parts.next(), parts.next(), parts.next()) else {
                return Err(ProtoError::Invalid("pq wrap"));
            };
            let dk = kems
                .iter()
                .filter_map(|k| k.keys())
                .find(|(_, ek)| kem_kid(&ek.as_bytes()) == kid)
                .map(|(dk, _)| dk)
                .ok_or(ProtoError::Invalid("no such ML-KEM key (expired)"))?;
            let ct = base64::engine::general_purpose::STANDARD.decode(ct).map_err(|_| ProtoError::Invalid("pq wrap"))?;
            let ct = ml_kem::Ciphertext::<MlKem>::try_from(&ct[..]).map_err(|_| ProtoError::Invalid("pq wrap"))?;
            let ss = dk.decapsulate(&ct).map_err(|_| ProtoError::Invalid("decapsulate"))?;
            nip44_open(&hybrid_key(&ck, &ss), payload)?
        }
        None => nip44_open(&ck, &wrap.content)?,
    };
    let seal = Event::from_json(seal_json)?;
    if seal.kind != Kind::Seal || seal.verify().is_err() {
        return Err(ProtoError::Invalid("seal"));
    }
    let rumor_json = device.nip44_decrypt(&seal.pubkey, &seal.content).map_err(|e| ProtoError::Nostr(e.to_string()))?;
    let rumor = UnsignedEvent::from_json(rumor_json)?;
    if rumor.pubkey != seal.pubkey || rumor.verify_id().is_err() {
        return Err(ProtoError::Invalid("rumor author"));
    }
    Ok((seal.pubkey, rumor))
}

#[cfg(test)]
mod pq_tests {
    use super::*;

    #[test]
    fn hybrid_wraps() {
        let (me, dev, peer, peer_dev) = (Keys::generate(), Keys::generate(), Keys::generate(), Keys::generate());
        let k = KemSecret::generate(1);
        let to = To { pk: peer_dev.public_key(), kem: k.public() };
        let out = seal_message(&dev, &me.public_key(), &peer.public_key(), "kuantum", None, &[to.clone()]).unwrap();
        let w = &out.wraps[0].1;
        assert!(w.content.starts_with(PQ_PREFIX));
        assert!(w.tags.iter().any(|t| t.as_slice()[0] == "expiration"));
        let m = open_message(&peer_dev, &[k.clone()], w).unwrap();
        assert_eq!(m.text, "kuantum");
        // Its ML-KEM key gone: shut, even with the device key.
        assert!(open_message(&peer_dev, &[KemSecret::generate(2)], w).is_err());
        // No ML-KEM key on file: plain NIP-59, which still opens.
        let plain = seal_message(&dev, &me.public_key(), &peer.public_key(), "düz", None, &[peer_dev.public_key().into()]).unwrap();
        assert!(!plain.wraps[0].1.content.starts_with(PQ_PREFIX));
        assert_eq!(open_message(&peer_dev, &[], &plain.wraps[0].1).unwrap().text, "düz");
    }
}

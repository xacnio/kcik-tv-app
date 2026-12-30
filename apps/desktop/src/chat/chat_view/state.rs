//! What chat remembers between runs in `chat_state.json`: mentions per channel, agreed rules (by hash), and
//! recently used emotes per channel.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, RwLock};

/// Mentions kept per channel.
const KEEP_MENTIONS: usize = 100;
const KEEP_RECENT: usize = 60;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct SavedMention {
    pub name: String,
    pub color: Option<String>,
    /// Plain text (emotes as their names).
    pub text: String,
    pub ms: i64,
    /// The message's id, its sender, and its raw text (with emote tags): for Reply and Go to message.
    pub id: String,
    pub slug: String,
    pub sender_id: i64,
    pub content: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct RecentEmote {
    /// `[emote:id:name]`.
    pub tag: String,
    pub url: String,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Stored {
    mentions: HashMap<String, Vec<SavedMention>>,
    rules_agreed: Vec<String>,
    /// The rules text agreed to per channel (its hash): changed rules are asked again.
    rules_hashes: HashMap<String, String>,
    recent_emotes: Vec<RecentEmote>,
    /// Recently used emotes per channel.
    channel_recents: HashMap<String, Vec<RecentEmote>>,
}

static STATE: LazyLock<RwLock<Stored>> = LazyLock::new(|| {
    let stored = path()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice::<Stored>(&b).ok())
        .unwrap_or_default();
    RwLock::new(stored)
});

fn path() -> Option<std::path::PathBuf> {
    crate::system::secret::config_dir().map(|d| d.join("chat_state.json"))
}

fn save(state: &Stored) {
    let Some(path) = path() else { return };
    match serde_json::to_vec_pretty(state) {
        Ok(bytes) => {
            if let Err(e) = std::fs::write(&path, bytes) {
                log::warn!("saving chat state: {e}");
            }
        }
        Err(e) => log::warn!("saving chat state: {e}"),
    }
}

fn key(slug: &str) -> String {
    slug.to_lowercase()
}

pub fn mentions(slug: &str) -> Vec<SavedMention> {
    STATE
        .read()
        .unwrap()
        .mentions
        .get(&key(slug))
        .cloned()
        .unwrap_or_default()
}

pub fn add_mention(slug: &str, mention: SavedMention) {
    let mut state = STATE.write().unwrap();
    let list = state.mentions.entry(key(slug)).or_default();
    // Seen by a panel and the chats list both: once.
    if !mention.id.is_empty() && list.iter().any(|m| m.id == mention.id) {
        return;
    }
    list.push(mention);
    let extra = list.len().saturating_sub(KEEP_MENTIONS);
    list.drain(..extra);
    save(&state);
}

pub fn clear_mentions(slug: &str) {
    let mut state = STATE.write().unwrap();
    state.mentions.remove(&key(slug));
    save(&state);
}

/// Drops one mention from a channel's inbox.
pub fn remove_mention(slug: &str, mention: &SavedMention) {
    let mut state = STATE.write().unwrap();
    if let Some(list) = state.mentions.get_mut(&key(slug)) {
        if let Some(pos) = list.iter().position(|m| m == mention) {
            list.remove(pos);
            save(&state);
        }
    }
}

/// A short, stable fingerprint of a rules text (FNV-1a over its trimmed text).
pub fn rules_hash(rules: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in rules.trim().bytes() {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// Whether these rules were agreed to here; a channel agreed before hashes were kept counts (and remembers it).
pub fn rules_agreed(slug: &str, rules: &str) -> bool {
    let k = key(slug);
    let hash = rules_hash(rules);
    {
        let state = STATE.read().unwrap();
        if let Some(agreed) = state.rules_hashes.get(&k) {
            return *agreed == hash;
        }
        if !state.rules_agreed.contains(&k) {
            return false;
        }
    }
    let mut state = STATE.write().unwrap();
    state.rules_hashes.insert(k, hash);
    save(&state);
    true
}

pub fn agree_rules(slug: &str, rules: &str) {
    let mut state = STATE.write().unwrap();
    let k = key(slug);
    if !state.rules_agreed.contains(&k) {
        state.rules_agreed.push(k.clone());
    }
    state.rules_hashes.insert(k, rules_hash(rules));
    save(&state);
}

/// Bumped whenever recent emotes change (for views that keep what they worked out from them).
static RECENTS_GENERATION: AtomicU64 = AtomicU64::new(0);

pub fn recents_generation() -> u64 {
    RECENTS_GENERATION.load(Ordering::Relaxed)
}

/// Recently used emotes in a channel, newest first (the ones used anywhere until it has its own).
pub fn recent_emotes(slug: &str) -> Vec<RecentEmote> {
    let state = STATE.read().unwrap();
    state
        .channel_recents
        .get(&key(slug))
        .unwrap_or(&state.recent_emotes)
        .clone()
}

/// Moves (or adds) a sent message's emotes to the front, in the channel's list and the global one.
pub fn use_emotes(slug: &str, used: Vec<RecentEmote>) {
    if used.is_empty() {
        return;
    }
    let mut state = STATE.write().unwrap();
    let k = key(slug);
    let mut list = state
        .channel_recents
        .get(&k)
        .unwrap_or(&state.recent_emotes)
        .clone();
    let mut global = state.recent_emotes.clone();
    for emote in used.into_iter().rev() {
        for l in [&mut list, &mut global] {
            l.retain(|e| e.tag != emote.tag);
            l.insert(0, emote.clone());
            l.truncate(KEEP_RECENT);
        }
    }
    state.recent_emotes = global;
    state.channel_recents.insert(k, list);
    RECENTS_GENERATION.fetch_add(1, Ordering::Relaxed);
    save(&state);
}

#[cfg(test)]
mod tests {
    use super::rules_hash;

    #[test]
    fn rules_hash_is_stable() {
        assert_eq!(rules_hash(" Be nice \n"), rules_hash("Be nice"));
        assert_ne!(rules_hash("Be nice"), rules_hash("Be nicer"));
        assert_eq!(rules_hash(""), "cbf29ce484222325");
    }
}

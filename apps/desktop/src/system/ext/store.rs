//! Which extensions are on (`<config dir>/KCIKTV/extensions.json`); all are off until turned on.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, RwLock};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Stored {
    enabled: BTreeMap<String, bool>,
    /// Small choices an extension's panel remembers (Blerp's preview volume, grid or list).
    prefs: BTreeMap<String, serde_json::Value>,
}

static STORED: LazyLock<RwLock<Stored>> = LazyLock::new(|| RwLock::new(load()));
/// Bumped when an extension is toggled (or the folder is rescanned), so pages re-attach.
static GENERATION: AtomicU64 = AtomicU64::new(1);

fn path() -> Option<std::path::PathBuf> {
    Some(crate::system::secret::config_dir()?.join("extensions.json"))
}

fn load() -> Stored {
    let mut stored: Stored = path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|text| {
            serde_json::from_str(&text)
                .inspect_err(|e| log::warn!("extensions.json unreadable: {e}"))
                .ok()
        })
        .unwrap_or_default();
    // Migrate the Blerp switch from before extensions existed.
    if !stored.enabled.contains_key(super::blerp::ID) && super::blerp::session::legacy_enabled() {
        stored.enabled.insert(super::blerp::ID.to_string(), true);
    }
    stored
}

fn save(stored: &Stored) {
    let Some(path) = path() else { return };
    match serde_json::to_vec_pretty(stored) {
        Ok(bytes) => {
            if let Err(e) = crate::system::secret::write_private(&path, &bytes) {
                log::warn!("saving extensions.json failed: {e}");
            }
        }
        Err(e) => log::warn!("extensions.json not encodable: {e}"),
    }
}

pub fn enabled(id: &str) -> bool {
    STORED
        .read()
        .unwrap()
        .enabled
        .get(id)
        .copied()
        .unwrap_or(false)
}

pub fn set_enabled(id: &str, on: bool) {
    let stored = {
        let mut s = STORED.write().unwrap();
        s.enabled.insert(id.to_string(), on);
        s.clone()
    };
    save(&stored);
    bump();
}

pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

pub fn bump() {
    GENERATION.fetch_add(1, Ordering::Relaxed);
    bump_view();
}

/// Bumped when a button's look changes off the app's thread (a web page's badge, a link it asks for).
static VIEW: AtomicU64 = AtomicU64::new(1);

pub fn bump_view() {
    VIEW.fetch_add(1, Ordering::Relaxed);
}

pub fn view_generation() -> u64 {
    VIEW.load(Ordering::Relaxed)
}

/// A choice an extension's panel remembered.
pub fn pref(key: &str) -> Option<serde_json::Value> {
    STORED.read().unwrap().prefs.get(key).cloned()
}

/// Remembers a choice; the file is written once things settle (a dragged slider writes once).
pub fn set_pref(key: &str, value: serde_json::Value) {
    {
        let mut s = STORED.write().unwrap();
        if s.prefs.get(key) == Some(&value) {
            return;
        }
        s.prefs.insert(key.to_string(), value);
    }
    let seq = PREF_SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(2));
        if PREF_SEQ.load(Ordering::Relaxed) == seq {
            let stored = STORED.read().unwrap().clone();
            save(&stored);
        }
    });
}

/// Bumped by each [`set_pref`]: only the last one in a burst writes the file.
static PREF_SEQ: AtomicU64 = AtomicU64::new(0);

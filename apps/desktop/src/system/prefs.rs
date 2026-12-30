//! What the discovery pages and the layout remember between runs, kept in `<config dir>/KCIKTV/discovery.json`.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{LazyLock, RwLock};

/// Hidden by default, as on Android (`blocked_categories`).
pub const DEFAULT_HIDDEN: &[&str] = &["Pools, Hot Tubs & Beaches"];
const MAX_RECENT_CATEGORIES: usize = 12;
const MAX_HISTORY: usize = 20;
/// As on Android (`recent_watched_slugs`).
const MAX_RECENT_WATCHED: usize = 30;
const MAX_RECENT_EMOJI: usize = 32;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecentCategory {
    pub slug: String,
    pub name: String,
    pub image: String,
}

/// One search history entry: a query, or a channel or category picked from it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HistoryItem {
    Query {
        text: String,
    },
    Channel {
        slug: String,
        name: String,
        avatar: String,
    },
    Category {
        slug: String,
        name: String,
        image: String,
    },
}

impl HistoryItem {
    fn key(&self) -> String {
        match self {
            HistoryItem::Query { text } => format!("q:{}", text.to_lowercase()),
            HistoryItem::Channel { slug, .. } => format!("c:{slug}"),
            HistoryItem::Category { slug, .. } => format!("k:{slug}"),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// Category names never shown (Android keys them by name too).
    pub hidden_categories: Vec<String>,
    pub recent_categories: Vec<RecentCategory>,
    /// Newest first.
    pub search_history: Vec<HistoryItem>,
    /// Stream lists as rows instead of a grid.
    pub list_layout: bool,
    /// The UI language picked in Settings (`en`, `tr`, …); `None` follows the system.
    pub ui_language: Option<String>,
    /// The Home hero's muted live preview is off (on by default).
    pub live_previews_off: bool,
    /// Channels whose live stream was opened lately, newest first (orders Home's "Live now" row).
    pub recent_watched: Vec<String>,
    /// The welcome has played (or this install predates it).
    pub intro_seen: bool,
    /// The welcome plays on every start, not only the first.
    pub intro_every_start: bool,
    /// The watch page's dragged chat width (`None`: the default).
    pub chat_width: Option<f32>,
    /// Widget windows' background opacity, 0.2–1 (`None`: opaque).
    pub widget_opacity: Option<f32>,
    /// The dragged open sidebar width (`None`: the default).
    pub sidebar_width: Option<f32>,
    /// The sidebar was left collapsed to its avatars.
    pub sidebar_collapsed: bool,
    /// The sidebar's moderated list height (`None`: one row).
    pub sidebar_moderated_h: Option<f32>,
    /// The sidebar's followed list height (`None`: nine and a half rows).
    pub sidebar_followed_h: Option<f32>,
    /// The sidebar was left hidden (the logo shows it again).
    pub sidebar_hidden: bool,
    /// The mod view's widget arrangement (`None`: Kick's default).
    pub mod_layout: Option<ModLayoutPref>,
    /// Lowercase channel slugs left in the mod view: their watch page opens in it.
    pub mod_view_channels: Vec<String>,
    /// Discord Rich Presence is on (off by default).
    pub discord_presence: bool,
    /// The presence appears as the "Kick" Discord application, not "KCIKTV".
    pub discord_as_kick: bool,
    /// Kick user ids with encrypted messages turned on here.
    pub secure_accounts: Vec<i64>,
    /// Unicode emoji picked lately, newest first.
    pub recent_emoji: Vec<String>,
    /// Anonymous usage counts are turned off (on by default; see `analytics.rs`).
    pub analytics_off: bool,
    /// The random install id those counts carry (empty until the first one).
    pub analytics_id: String,
    /// The one-time "usage counts are on" notice was shown.
    pub analytics_notice_seen: bool,
}

/// Where the mod view's widgets are (their keys, in order).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ModLayoutPref {
    /// The stream preview at the top of the left column.
    pub preview: bool,
    /// Side by side under the preview.
    pub left: Vec<String>,
    /// Stacked in the column right of the chat.
    pub right: Vec<String>,
    /// Stacked in the middle column (the chat's by default; `None` in older files).
    pub middle: Option<Vec<String>>,
    /// The dragged right column width.
    pub right_w: Option<f32>,
    /// The preview's dragged share of the left column's height.
    pub preview_frac: Option<f32>,
    /// Each widget's dragged share of its column or row (1 when missing).
    pub weights: std::collections::HashMap<String, f32>,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            hidden_categories: DEFAULT_HIDDEN.iter().map(|s| s.to_string()).collect(),
            recent_categories: Vec::new(),
            search_history: Vec::new(),
            list_layout: false,
            ui_language: None,
            live_previews_off: false,
            recent_watched: Vec::new(),
            intro_seen: false,
            intro_every_start: false,
            chat_width: None,
            widget_opacity: None,
            sidebar_width: None,
            sidebar_collapsed: false,
            sidebar_moderated_h: None,
            sidebar_followed_h: None,
            sidebar_hidden: false,
            mod_layout: None,
            mod_view_channels: Vec::new(),
            discord_presence: false,
            discord_as_kick: false,
            secure_accounts: Vec::new(),
            recent_emoji: Vec::new(),
            analytics_off: false,
            analytics_id: String::new(),
            analytics_notice_seen: false,
        }
    }
}

fn path() -> Option<PathBuf> {
    let base = dirs::config_dir().or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))?;
    Some(base.join(crate::system::secret::app_dir_name()).join("discovery.json"))
}

/// The file existed at start: this install ran before.
static EXISTED: LazyLock<bool> = LazyLock::new(|| path().is_some_and(|p| p.exists()));

static PREFS: LazyLock<RwLock<Prefs>> = LazyLock::new(|| {
    LazyLock::force(&EXISTED);
    let loaded = path()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|bytes| match serde_json::from_slice::<Prefs>(&bytes) {
            Ok(p) => Some(p),
            Err(e) => {
                log::warn!("discovery.json unreadable, starting over: {e}");
                None
            }
        });
    RwLock::new(loaded.unwrap_or_default())
});

pub fn get() -> Prefs {
    PREFS.read().unwrap().clone()
}

/// Changes the prefs and saves them off the UI thread.
pub fn update(change: impl FnOnce(&mut Prefs)) {
    let snapshot = {
        let mut prefs = PREFS.write().unwrap();
        change(&mut prefs);
        prefs.clone()
    };
    let Some(path) = path() else { return };
    let _ = std::thread::Builder::new()
        .name("prefs-save".into())
        .spawn(move || {
            let Ok(bytes) = serde_json::to_vec_pretty(&snapshot) else {
                return;
            };
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            // Write then rename, so a crash never leaves half a file.
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, bytes)
                .and_then(|_| std::fs::rename(&tmp, &path))
                .is_err()
            {
                log::warn!("could not save {}", path.display());
            }
        });
}

pub fn is_hidden(category_name: &str) -> bool {
    !category_name.is_empty()
        && PREFS
            .read()
            .unwrap()
            .hidden_categories
            .iter()
            .any(|h| h.eq_ignore_ascii_case(category_name))
}

pub fn hide_category(name: &str) {
    if name.is_empty() || is_hidden(name) {
        return;
    }
    let name = name.to_string();
    update(|p| p.hidden_categories.push(name));
}

pub fn unhide_category(name: &str) {
    update(|p| {
        p.hidden_categories
            .retain(|h| !h.eq_ignore_ascii_case(name))
    });
}

pub fn remember_category(slug: &str, name: &str, image: &str) {
    let entry = RecentCategory {
        slug: slug.into(),
        name: name.into(),
        image: image.into(),
    };
    update(|p| {
        p.recent_categories.retain(|c| c.slug != entry.slug);
        p.recent_categories.insert(0, entry);
        p.recent_categories.truncate(MAX_RECENT_CATEGORIES);
    });
}

/// Remembers that `slug`'s live stream was opened (newest first).
pub fn remember_watched(slug: &str) {
    if slug.is_empty()
        || PREFS
            .read()
            .unwrap()
            .recent_watched
            .first()
            .is_some_and(|s| s.eq_ignore_ascii_case(slug))
    {
        return;
    }
    let slug = slug.to_ascii_lowercase();
    update(|p| {
        p.recent_watched.retain(|s| !s.eq_ignore_ascii_case(&slug));
        p.recent_watched.insert(0, slug);
        p.recent_watched.truncate(MAX_RECENT_WATCHED);
    });
}

/// How recently `slug` was watched: 0 for the latest, `None` when not lately.
pub fn watched_rank(slug: &str) -> Option<usize> {
    PREFS
        .read()
        .unwrap()
        .recent_watched
        .iter()
        .position(|s| s.eq_ignore_ascii_case(slug))
}

pub fn recent_emoji() -> Vec<String> {
    PREFS.read().unwrap().recent_emoji.clone()
}

pub fn remember_emoji(emoji: &str) {
    let first = PREFS.read().unwrap().recent_emoji.first().cloned();
    if emoji.is_empty() || first.as_deref() == Some(emoji) {
        return;
    }
    let emoji = emoji.to_string();
    update(|p| {
        p.recent_emoji.retain(|e| *e != emoji);
        p.recent_emoji.insert(0, emoji);
        p.recent_emoji.truncate(MAX_RECENT_EMOJI);
    });
}

pub fn add_history(item: HistoryItem) {
    if let HistoryItem::Query { text } = &item {
        if text.trim().is_empty() {
            return;
        }
    }
    update(|p| {
        let key = item.key();
        p.search_history.retain(|h| h.key() != key);
        p.search_history.insert(0, item);
        p.search_history.truncate(MAX_HISTORY);
    });
}

pub fn remove_history(index: usize) {
    update(|p| {
        if index < p.search_history.len() {
            p.search_history.remove(index);
        }
    });
}

pub fn clear_history() {
    update(|p| p.search_history.clear());
}

/// The first start of a new install. An install updated from a version without the welcome already has its file,
/// so it isn't shown there.
pub fn intro_first_start() -> bool {
    let seen = PREFS.read().unwrap().intro_seen;
    !seen && !*EXISTED
}

pub fn set_intro_seen() {
    if !PREFS.read().unwrap().intro_seen {
        update(|p| p.intro_seen = true);
    }
}

pub fn intro_every_start() -> bool {
    PREFS.read().unwrap().intro_every_start
}

pub fn set_intro_every_start(on: bool) {
    update(|p| p.intro_every_start = on);
}

pub fn list_layout() -> bool {
    PREFS.read().unwrap().list_layout
}

pub fn set_list_layout(list: bool) {
    update(|p| p.list_layout = list);
}

/// The Home hero plays a muted live preview of the featured stream.
pub fn live_previews() -> bool {
    !PREFS.read().unwrap().live_previews_off
}

#[allow(dead_code)] // The settings page exposes it.
pub fn set_live_previews(on: bool) {
    update(|p| p.live_previews_off = !on);
}

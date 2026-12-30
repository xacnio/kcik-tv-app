//! Chat senders' pictures for the Chats page's bubbles. Messages carry no picture, so each sender's card is
//! asked for it, one at a time with a gap (Kick's rate limit), newest first, the queue capped. Kept for a day;
//! the name-to-picture list is saved now and then, the pictures by `images::get_kept`.

use super::ChatPanel;
use crate::system::rt;
use gpui::{AsyncApp, Context, SharedString, WeakEntity};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

/// A picture is asked again after this long (ms).
const FRESH_MS: i64 = 24 * 60 * 60 * 1000;
/// Someone without a picture (or a failed look-up) is asked again after this long (ms).
const MISS_MS: i64 = 2 * 60 * 60 * 1000;
/// The list on disk is written at most this often.
const SAVE_EVERY: Duration = Duration::from_secs(5 * 60);
const FILE: &str = "chat_avatars.json";
/// Between two look-ups.
const GAP: Duration = Duration::from_millis(400);
/// After Kick said "too many requests".
const BACKOFF: Duration = Duration::from_secs(20);
/// Look-ups waiting at most (the oldest go: they have scrolled away).
const MAX_QUEUE: usize = 80;
/// Panels are redrawn with new pictures at most this often.
const NOTIFY_EVERY: Duration = Duration::from_millis(800);
/// Kept people at most (past it, the stale ones go).
const MAX_CACHE: usize = 1500;

struct Entry {
    pic: Option<SharedString>,
    /// When it was read (unix ms).
    at: i64,
}

impl Entry {
    fn fresh(&self) -> bool {
        let age = kciktv_core::format::now_ms() - self.at;
        (0..if self.pic.is_some() {
            FRESH_MS
        } else {
            MISS_MS
        })
            .contains(&age)
    }
}

#[derive(Default)]
struct State {
    cache: HashMap<String, Entry>,
    /// (channel slug, username), newest at the back.
    queue: VecDeque<(String, String)>,
    queued: HashSet<String>,
    running: bool,
    /// The panels that asked: redrawn when pictures come.
    waiting: Vec<WeakEntity<ChatPanel>>,
    loaded: bool,
    /// Changed since the list was last saved.
    unsaved: bool,
    saved_at: Option<Instant>,
}

fn file() -> Option<std::path::PathBuf> {
    let dir = dirs::cache_dir()?.join(crate::system::secret::app_dir_name());
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.join(FILE))
}

/// The list saved last time (once a run).
fn load(s: &mut State) {
    if s.loaded {
        return;
    }
    s.loaded = true;
    let Some(text) = file().and_then(|f| std::fs::read_to_string(f).ok()) else {
        return;
    };
    let saved: HashMap<String, (Option<String>, i64)> =
        serde_json::from_str(&text).unwrap_or_default();
    for (k, (pic, at)) in saved {
        let entry = Entry {
            pic: pic.map(Into::into),
            at,
        };
        if entry.fresh() {
            s.cache.entry(k).or_insert(entry);
        }
    }
}

/// Saves the list when it changed, at most every [`SAVE_EVERY`] (`force`: whatever the time).
fn save(s: &mut State, force: bool) {
    if !s.unsaved || (!force && s.saved_at.is_some_and(|t| t.elapsed() < SAVE_EVERY)) {
        return;
    }
    s.unsaved = false;
    s.saved_at = Some(Instant::now());
    let list: HashMap<&String, (Option<&str>, i64)> = s
        .cache
        .iter()
        .filter(|(_, e)| e.fresh())
        .map(|(k, e)| (k, (e.pic.as_ref().map(|p| p.as_ref()), e.at)))
        .collect();
    let Ok(text) = serde_json::to_string(&list) else {
        return;
    };
    rt::handle().spawn(async move {
        if let Some(path) = file() {
            let tmp = path.with_extension("tmp");
            if std::fs::write(&tmp, text).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
        }
    });
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn key(name: &str) -> String {
    name.trim().to_lowercase()
}

/// `name`'s picture when known; asks for it (queued) when not, or when it's old.
pub(super) fn get(channel: &str, name: &str, cx: &mut Context<ChatPanel>) -> Option<SharedString> {
    if name.trim().is_empty() || channel.is_empty() {
        return None;
    }
    let k = key(name);
    let me = cx.weak_entity();
    let (pic, start) = STATE.with_borrow_mut(|s| {
        load(s);
        // Known to have no picture: Kick's default for their name.
        let (pic, fresh) = s.cache.get(&k).map_or((None, false), |e| {
            let pic = e.pic.clone().or_else(|| Some(kciktv_core::format::default_avatar_url(name).into()));
            (pic, e.fresh())
        });
        if !fresh && !s.queued.contains(&k) {
            s.queued.insert(k.clone());
            s.queue.push_back((channel.to_string(), name.to_string()));
            while s.queue.len() > MAX_QUEUE {
                if let Some((_, old)) = s.queue.pop_front() {
                    s.queued.remove(&key(&old));
                }
            }
            if !s.waiting.iter().any(|w| w.entity_id() == me.entity_id()) {
                s.waiting.push(me.clone());
            }
        }
        let start = !s.running && !s.queue.is_empty();
        if start {
            s.running = true;
        }
        (pic, start)
    });
    if start {
        cx.spawn(async move |_, cx| run(cx).await).detach();
    }
    pic
}

/// A picture just read (the user card): kept fresh from now.
pub(super) fn put(name: &str, pic: Option<&str>) {
    let pic = pic
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| SharedString::from(p.to_string()));
    STATE.with_borrow_mut(|s| {
        load(s);
        insert(s, key(name), pic);
    });
}

fn insert(s: &mut State, k: String, pic: Option<SharedString>) {
    if s.cache.len() >= MAX_CACHE {
        s.cache.retain(|_, e| e.fresh());
    }
    let changed = s.cache.get(&k).is_none_or(|e| e.pic != pic);
    s.cache.insert(
        k,
        Entry {
            pic,
            at: kciktv_core::format::now_ms(),
        },
    );
    // Only a new or changed picture is worth a write (a refreshed date isn't).
    s.unsaved |= changed;
}

async fn run(cx: &mut AsyncApp) {
    let mut dirty = false;
    let mut notified = Instant::now();
    loop {
        let next = STATE.with_borrow_mut(|s| {
            let next = s.queue.pop_back();
            if next.is_none() {
                s.running = false;
            }
            next
        });
        let Some((channel, name)) = next else { break };
        let who = name.clone();
        let result = rt::spawn(async move { rt::api().channel_user(&channel, &who).await }).await;
        let k = key(&name);
        let mut wait = GAP;
        STATE.with_borrow_mut(|s| match result {
            Some(Ok(user)) => {
                s.queued.remove(&k);
                insert(
                    s,
                    k,
                    user.profile_pic
                        .filter(|p| !p.trim().is_empty())
                        .map(Into::into),
                );
                dirty = true;
            }
            Some(Err(e)) if e.status() == Some(429) => {
                // Not kept: asked again (when still in sight) after the pause.
                wait = BACKOFF;
                s.queued.remove(&k);
                log::debug!("chat pictures: rate limited, pausing");
            }
            Some(Err(e)) => {
                s.queued.remove(&k);
                log::debug!("chat picture of {name}: {e}");
                insert(s, k, None);
            }
            None => {
                s.queued.remove(&k);
            }
        });
        STATE.with_borrow_mut(|s| save(s, false));
        if dirty && notified.elapsed() >= NOTIFY_EVERY {
            notify(cx);
            dirty = false;
            notified = Instant::now();
        }
        cx.background_executor().timer(wait).await;
    }
    if dirty {
        notify(cx);
    }
    STATE.with_borrow_mut(|s| save(s, false));
}

fn notify(cx: &mut AsyncApp) {
    let panels = STATE.with_borrow_mut(|s| {
        s.waiting.retain(|w| w.upgrade().is_some());
        s.waiting.clone()
    });
    for panel in panels {
        let _ = panel.update(cx, |_, cx| cx.notify());
    }
}

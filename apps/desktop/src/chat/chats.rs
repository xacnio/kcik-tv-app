//! Chats: channels whose chat the app follows the whole time it runs (in the tray too), listed like a
//! messenger's conversations. One socket carries every chat; only the channel list is saved (`chats.json`),
//! the newest message of each is kept in memory, and a chat a panel has open is left to that panel.

use crate::{system::rt, account::session};
use gpui::{App, SharedString};
use kciktv_core::chat::events::ChatEvent;
use kciktv_core::chat::{ChatClient, ChatListener, Publication};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, LazyLock, Mutex, RwLock};
use std::time::{Duration, Instant};

/// How often the socket's messages are taken in.
const TICK: Duration = Duration::from_millis(300);
/// The list is drawn again at most this often while messages pour in.
const REDRAW_EVERY: Duration = Duration::from_millis(700);

/// A chat in the list.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Room {
    pub slug: String,
    pub name: String,
    pub avatar: String,
    pub channel_id: i64,
    pub chatroom_id: i64,
    pub verified: bool,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    rooms: Vec<Room>,
}

/// The newest message of a chat, as the list shows it.
#[derive(Clone, Debug, Default)]
pub struct Last {
    pub name: SharedString,
    pub time: SharedString,
    pub mine: bool,
    /// Its text and emotes (the list draws the emotes).
    pub parts: Vec<kciktv_core::chat::events::ContentPart>,
}

#[derive(Default)]
struct Live {
    last: Option<Last>,
    unread: u32,
    mentions: u32,
}

#[derive(Default)]
struct State {
    saved: Saved,
    live: HashMap<i64, Live>,
    /// The chat the Chats page shows (its messages are read as they come while the window is in sight).
    open: Option<i64>,
}

static STATE: LazyLock<RwLock<State>> = LazyLock::new(|| {
    RwLock::new(State {
        saved: path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default(),
        ..Default::default()
    })
});

/// Bumped on any change the list shows.
static GENERATION: AtomicU64 = AtomicU64::new(0);
/// Bumped when chats are added or removed (the socket's subscriptions follow).
static ROOMS: AtomicU64 = AtomicU64::new(0);

fn path() -> Option<std::path::PathBuf> {
    Some(crate::system::secret::config_dir()?.join("chats.json"))
}

fn save(saved: &Saved) {
    let Some(p) = path() else { return };
    if let Ok(json) = serde_json::to_vec_pretty(saved) {
        if let Err(e) = crate::system::secret::write_private(&p, &json) {
            log::warn!("saving the chats list failed: {e}");
        }
    }
}

fn changed() {
    GENERATION.fetch_add(1, Ordering::Relaxed);
}

pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

pub fn rooms() -> Vec<Room> {
    STATE.read().unwrap().saved.rooms.clone()
}

/// The newest message, unread messages and unread mentions of a chat.
pub fn glance(chatroom_id: i64) -> (Option<Last>, u32, u32) {
    let state = STATE.read().unwrap();
    match state.live.get(&chatroom_id) {
        Some(l) => (l.last.clone(), l.unread, l.mentions),
        None => (None, 0, 0),
    }
}

/// Unread mentions in every chat (the title bar's dot).
pub fn unread_mentions() -> u32 {
    STATE
        .read()
        .unwrap()
        .live
        .values()
        .map(|l| l.mentions)
        .sum()
}

/// Adds a chat at the top of the list (again: moved there).
pub fn add(room: Room) {
    let mut state = STATE.write().unwrap();
    state
        .saved
        .rooms
        .retain(|r| r.chatroom_id != room.chatroom_id);
    state.saved.rooms.insert(0, room);
    save(&state.saved);
    drop(state);
    ROOMS.fetch_add(1, Ordering::Relaxed);
    changed();
}

pub fn remove(chatroom_id: i64) {
    let mut state = STATE.write().unwrap();
    state.saved.rooms.retain(|r| r.chatroom_id != chatroom_id);
    state.live.remove(&chatroom_id);
    if state.open == Some(chatroom_id) {
        state.open = None;
    }
    save(&state.saved);
    drop(state);
    ROOMS.fetch_add(1, Ordering::Relaxed);
    changed();
}

/// The chat the Chats page shows (none when it shows another view or is closed); it is read.
pub fn set_open(chatroom_id: Option<i64>) {
    let mut state = STATE.write().unwrap();
    if state.open == chatroom_id {
        return;
    }
    state.open = chatroom_id;
    if let Some(live) = chatroom_id.and_then(|id| state.live.get_mut(&id)) {
        live.unread = 0;
        live.mentions = 0;
    }
    drop(state);
    changed();
}

/// Every chat's mentions read (the Mentions view was opened).
pub fn read_mentions() {
    let mut state = STATE.write().unwrap();
    for live in state.live.values_mut() {
        live.mentions = 0;
    }
    drop(state);
    changed();
}

struct Listener(Mutex<Sender<Publication>>);

impl ChatListener for Listener {
    fn auth_token(&self) -> Option<String> {
        session::raw_token()
    }
    fn user_id(&self) -> i64 {
        session::user().map(|u| u.id).unwrap_or(0)
    }
    fn on_connected(&self) {}
    fn on_disconnected(&self, reason: String) {
        log::debug!("chats: disconnected ({reason})");
    }
    fn on_reconnecting(&self, _attempt: u32, _max: u32) {}
    fn on_max_retries_reached(&self) {
        log::warn!("chats: the chat connection gave up");
    }
    fn on_subscribed(&self, _channel: String) {}
    fn on_event(&self, publication: Publication) {
        let _ = self.0.lock().unwrap().send(publication);
    }
}

/// `chatrooms.{id}.v2` → the chatroom's id.
fn chatroom_of(channel: &str) -> Option<i64> {
    channel
        .strip_prefix("chatrooms.")?
        .split('.')
        .next()?
        .parse()
        .ok()
}

/// Follows the chats for as long as the app runs.
pub fn start(cx: &mut App) {
    static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    peek_history(cx);
    let (tx, rx) = channel::<Publication>();
    let listener = Arc::new(Listener(Mutex::new(tx)));
    cx.spawn(async move |cx| {
        let mut client: Option<ChatClient> = None;
        let mut watched: HashSet<i64> = HashSet::new();
        let mut rooms_seen = u64::MAX;
        let mut drawn_gen = generation();
        let mut drawn_at = Instant::now();
        loop {
            cx.background_executor().timer(TICK).await;
            // The socket follows the list.
            let rooms_now = ROOMS.load(Ordering::Relaxed);
            if rooms_now != rooms_seen {
                rooms_seen = rooms_now;
                let wanted: HashSet<i64> = rooms().iter().map(|r| r.chatroom_id).collect();
                if wanted.is_empty() {
                    client = None;
                    watched.clear();
                } else {
                    let c = client.get_or_insert_with(|| {
                        let c = ChatClient::new(rt::handle(), rt::http(), listener.clone());
                        c.connect();
                        c
                    });
                    for id in wanted.difference(&watched) {
                        c.watch_chatroom(*id);
                    }
                    for id in watched.difference(&wanted) {
                        c.unwatch_chatroom(*id);
                    }
                    watched = wanted;
                }
            }
            let publications: Vec<Publication> = rx.try_iter().collect();
            if !publications.is_empty() {
                let _ = cx.update(|_| take_in(publications));
            }
            // Whoever shows the list draws it again (not on every message of a busy chat).
            let now_gen = generation();
            if now_gen != drawn_gen && drawn_at.elapsed() >= REDRAW_EVERY {
                drawn_gen = now_gen;
                drawn_at = Instant::now();
                let _ = cx.update(|cx| {
                    crate::pages::chats_page::changed(cx);
                    if let Some(root) = crate::root::current() {
                        root.update(cx, |_, cx| cx.notify());
                    }
                });
            }
        }
    })
    .detach();
}

/// Fetches the newest message of chats with none yet from Kick's history, one at a time (rate limits), once per run.
fn peek_history(cx: &mut App) {
    cx.spawn(async move |cx| {
        // Read (None), or could not be reached at that moment.
        let mut asked: HashMap<i64, Option<Instant>> = HashMap::new();
        loop {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            let next = {
                let state = STATE.read().unwrap();
                state
                    .saved
                    .rooms
                    .iter()
                    .find(|r| {
                        r.channel_id > 0
                            && !asked.contains_key(&r.chatroom_id)
                            && state.live.get(&r.chatroom_id).is_none_or(|l| l.last.is_none())
                    })
                    .map(|r| (r.chatroom_id, r.channel_id))
            };
            // Failed ones: again after a minute.
            asked.retain(|_, failed| failed.is_none_or(|at| at.elapsed() < Duration::from_secs(60)));
            let Some((id, channel_id)) = next else { continue };
            let result = rt::spawn(async move { rt::api().chat_history(channel_id, None).await }).await;
            match result {
                Some(Ok(history)) => {
                    asked.insert(id, None);
                    let messages = history.messages();
                    let _ = cx.update(|_| {
                        let Some(g) = messages.iter().rev().find_map(crate::chat::chat_view::glance) else {
                            return;
                        };
                        {
                            let mut state = STATE.write().unwrap();
                            let live = state.live.entry(id).or_default();
                            if live.last.is_some() {
                                return;
                            }
                            live.last = Some(Last {
                                name: g.name,
                                time: g.time,
                                mine: g.mine,
                                parts: g.parts,
                            });
                        }
                        changed();
                    });
                }
                _ => {
                    asked.insert(id, Some(Instant::now()));
                }
            }
            cx.background_executor().timer(Duration::from_millis(400)).await;
        }
    })
    .detach();
}

fn take_in(publications: Vec<Publication>) {
    let in_sight = crate::system::background::visible();
    let mut mentions: Vec<(String, kciktv_core::models::ChatMessage)> = Vec::new();
    {
        let mut state = STATE.write().unwrap();
        let slugs: HashMap<i64, String> = state
            .saved
            .rooms
            .iter()
            .map(|r| (r.chatroom_id, r.slug.clone()))
            .collect();
        for publication in publications {
            let ChatEvent::Message(m) = ChatEvent::from_publication(&publication) else {
                continue;
            };
            let Some(id) = m
                .chatroom_id
                .or_else(|| publication.channel.as_deref().and_then(chatroom_of))
            else {
                continue;
            };
            let Some(slug) = slugs.get(&id) else { continue };
            let Some(g) = crate::chat::chat_view::glance(&m) else {
                continue;
            };
            // Read as it comes: the conversation is on screen (here, or in a panel on the watch page).
            let seen = in_sight && (state.open == Some(id) || crate::chat::chat_view::joined(id));
            let live = state.live.entry(id).or_default();
            live.last = Some(Last {
                name: g.name,
                time: g.time,
                mine: g.mine,
                parts: g.parts,
            });
            if !seen && !g.mine {
                live.unread = live.unread.saturating_add(1);
                if g.mention {
                    live.mentions = live.mentions.saturating_add(1);
                }
            }
            if g.mention && !crate::chat::chat_view::joined(id) {
                mentions.push((slug.clone(), m));
            }
        }
    }
    for (slug, m) in &mentions {
        crate::chat::chat_view::inbox_mention(slug, m);
    }
    changed();
}

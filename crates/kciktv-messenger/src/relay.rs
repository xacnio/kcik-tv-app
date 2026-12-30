//! A small Nostr relay pool (NIP-01 over WebSockets): one task per relay that resends every open
//! subscription after each (re)connect and reconnects with a backoff from 1 s up to a minute.

use futures_util::{SinkExt, StreamExt};
use nostr::prelude::*;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::runtime::Handle;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;

pub use crate::proto::relay_url_ok;

/// Free public relays every client starts with.
pub const DEFAULT_RELAYS: &[&str] = &["wss://relay.damus.io", "wss://nos.lol", "wss://relay.primal.net", "wss://nostr.oxtr.dev"];
/// The first defaults: a list that still has them all gets the ones added since.
pub const FIRST_RELAYS: &[&str] = &["wss://relay.damus.io", "wss://nos.lol", "wss://relay.primal.net"];
/// Joined by every client while its own list is mostly down (the same for everyone, so two users
/// whose lists both fail still meet here). Never saved in the user's list.
pub const BACKUP_RELAYS: &[&str] =
    &["wss://nostr.mom", "wss://relay.nostr.band", "wss://offchain.pub", "wss://nostr-pub.wellorder.net", "wss://relay.snort.social"];
/// At most this many relays of someone else's list are written to (their directory may say more).
pub const MAX_PEER_RELAYS: usize = 4;

/// A relay of the pool and how it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelayState {
    pub url: String,
    pub up: bool,
    /// One of [`BACKUP_RELAYS`], joined because the user's own were down.
    pub backup: bool,
}

#[derive(Debug, Clone)]
pub enum RelayEvent {
    Connected(usize),
    Disconnected(usize),
    Event { relay: usize, sub: String, event: Box<Event> },
    Eose { relay: usize, sub: String },
    Ok { relay: usize, id: String, accepted: bool, message: String },
    Closed { relay: usize, sub: String, message: String },
}

pub struct Pool {
    urls: Vec<String>,
    /// The first `own` of `urls` are the user's; the rest are backups, connected only while
    /// `standby` says false.
    own: usize,
    senders: Vec<UnboundedSender<String>>,
    subs: Arc<Mutex<HashMap<String, String>>>,
    up: Arc<Vec<AtomicBool>>,
    standby: watch::Sender<bool>,
    tasks: Vec<JoinHandle<()>>,
}

impl Pool {
    /// The user's relays, connected now, and backups (those not among them) waiting for [`Pool::set_backups`].
    pub fn start(handle: &Handle, own: Vec<String>, backups: &[&str]) -> (Pool, UnboundedReceiver<RelayEvent>) {
        let (out, events) = unbounded_channel();
        let subs = Arc::new(Mutex::new(HashMap::new()));
        let mut urls = own;
        let own = urls.len();
        for b in backups {
            if !urls.iter().any(|u| u.trim_end_matches('/') == b.trim_end_matches('/')) {
                urls.push(b.to_string());
            }
        }
        let up = Arc::new((0..urls.len()).map(|_| AtomicBool::new(false)).collect::<Vec<_>>());
        let (standby, standby_rx) = watch::channel(true);
        let mut senders = Vec::new();
        let mut tasks = Vec::new();
        for (i, url) in urls.iter().enumerate() {
            let (tx, rx) = unbounded_channel();
            senders.push(tx);
            let gate = (i >= own).then(|| standby_rx.clone());
            tasks.push(handle.spawn(run(i, url.clone(), rx, subs.clone(), up.clone(), out.clone(), gate)));
        }
        (Pool { urls, own, senders, subs, up, standby, tasks }, events)
    }

    pub fn urls(&self) -> &[String] {
        &self.urls
    }

    /// The user's own relays (backups left out).
    pub fn own_urls(&self) -> &[String] {
        &self.urls[..self.own]
    }

    pub fn connected(&self) -> usize {
        self.up.iter().filter(|u| u.load(Ordering::Relaxed)).count()
    }

    /// How many of the user's own relays are connected.
    pub fn own_connected(&self) -> usize {
        self.up[..self.own].iter().filter(|u| u.load(Ordering::Relaxed)).count()
    }

    /// Relays in use: the user's, and the backups while they are on.
    pub fn active(&self) -> usize {
        if self.backups_on() { self.urls.len() } else { self.own }
    }

    pub fn backups_on(&self) -> bool {
        !*self.standby.borrow()
    }

    /// Connects the backups (or lets them go).
    pub fn set_backups(&self, on: bool) {
        self.standby.send_replace(!on);
    }

    /// Every relay in use and whether it is connected.
    pub fn status(&self) -> Vec<RelayState> {
        let on = self.backups_on();
        self.urls
            .iter()
            .enumerate()
            .filter(|(i, _)| *i < self.own || on)
            .map(|(i, u)| RelayState { url: u.clone(), up: self.is_up(i), backup: i >= self.own })
            .collect()
    }

    pub fn is_up(&self, relay: usize) -> bool {
        self.up.get(relay).map(|u| u.load(Ordering::Relaxed)).unwrap_or(false)
    }

    /// Opens (or replaces) a subscription on every relay, and again after every reconnect.
    pub fn subscribe(&self, sub: &str, filters: &[Filter]) {
        let req = req_json(sub, filters);
        self.subs.lock().unwrap().insert(sub.to_string(), req.clone());
        self.broadcast(req);
    }

    /// A subscription asked once (on the relays up now), not again after a reconnect.
    pub fn query(&self, sub: &str, filters: &[Filter]) {
        self.broadcast(req_json(sub, filters));
    }

    pub fn close(&self, sub: &str) {
        self.subs.lock().unwrap().remove(sub);
        self.broadcast(serde_json::json!(["CLOSE", sub]).to_string());
    }

    pub fn publish(&self, event: &Event) {
        self.broadcast(event_json(event));
    }

    pub fn publish_to(&self, relay: usize, event: &Event) {
        if let Some(tx) = self.senders.get(relay) {
            let _ = tx.send(event_json(event));
        }
    }

    fn broadcast(&self, text: String) {
        for tx in &self.senders {
            let _ = tx.send(text.clone());
        }
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        for t in &self.tasks {
            t.abort();
        }
    }
}

fn req_json(sub: &str, filters: &[Filter]) -> String {
    let mut arr = vec![serde_json::json!("REQ"), serde_json::json!(sub)];
    for f in filters {
        arr.push(serde_json::from_str(&f.as_json()).unwrap_or(serde_json::Value::Null));
    }
    serde_json::Value::Array(arr).to_string()
}

fn event_json(event: &Event) -> String {
    format!("[\"EVENT\",{}]", event.as_json())
}

async fn run(
    idx: usize,
    url: String,
    mut cmds: UnboundedReceiver<String>,
    subs: Arc<Mutex<HashMap<String, String>>>,
    up: Arc<Vec<AtomicBool>>,
    out: UnboundedSender<RelayEvent>,
    mut gate: Option<watch::Receiver<bool>>,
) {
    let mut pause = 1u64;
    loop {
        // A backup waits until it is needed; what is sent meanwhile is not for it.
        if let Some(g) = gate.as_mut() {
            while *g.borrow_and_update() {
                tokio::select! {
                    c = g.changed() => if c.is_err() { return },
                    c = cmds.recv() => if c.is_none() { return },
                }
            }
        }
        let conn = tokio::time::timeout(Duration::from_secs(12), tokio_tungstenite::connect_async(url.as_str())).await;
        let ws = match conn {
            Ok(Ok((ws, _))) => ws,
            Ok(Err(e)) => {
                log::debug!("relay {url}: connect failed: {e}");
                tokio::time::sleep(Duration::from_secs(pause)).await;
                pause = (pause * 2).min(60);
                continue;
            }
            Err(_) => {
                log::debug!("relay {url}: connect timed out");
                tokio::time::sleep(Duration::from_secs(pause)).await;
                pause = (pause * 2).min(60);
                continue;
            }
        };
        let since = tokio::time::Instant::now();
        let (mut write, mut read) = ws.split();
        up[idx].store(true, Ordering::Relaxed);
        let _ = out.send(RelayEvent::Connected(idx));
        // Resend the subscriptions opened before this connection.
        let reqs: Vec<String> = subs.lock().unwrap().values().cloned().collect();
        let mut ok = true;
        for r in reqs {
            if write.send(Message::Text(r.into())).await.is_err() {
                ok = false;
                break;
            }
        }
        let mut ping = tokio::time::interval(Duration::from_secs(45));
        ping.tick().await;
        while ok {
            tokio::select! {
                m = read.next() => match m {
                    Some(Ok(Message::Text(t))) => {
                        if let Some(ev) = parse(idx, t.as_str()) {
                            let _ = out.send(ev);
                        }
                    }
                    Some(Ok(Message::Ping(p))) => {
                        if write.send(Message::Pong(p)).await.is_err() { break; }
                    }
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    _ => {}
                },
                c = cmds.recv() => match c {
                    Some(text) => {
                        if write.send(Message::Text(text.into())).await.is_err() { break; }
                    }
                    // The pool is gone.
                    None => {
                        let _ = write.close().await;
                        up[idx].store(false, Ordering::Relaxed);
                        return;
                    }
                },
                _ = ping.tick() => {
                    if write.send(Message::Ping(Default::default())).await.is_err() { break; }
                }
                // A backup no longer needed.
                c = wait_standby(&mut gate) => {
                    if c {
                        let _ = write.close().await;
                        pause = 1;
                        break;
                    }
                }
            }
        }
        up[idx].store(false, Ordering::Relaxed);
        let _ = out.send(RelayEvent::Disconnected(idx));
        // A connection that held a while resets the backoff.
        if since.elapsed() > Duration::from_secs(60) {
            pause = 1;
        }
        tokio::time::sleep(Duration::from_secs(pause)).await;
        pause = (pause * 2).min(60);
    }
}

/// Resolves (true) when a backup's gate closes; never for the user's own relays.
async fn wait_standby(gate: &mut Option<watch::Receiver<bool>>) -> bool {
    match gate {
        Some(g) => {
            if g.changed().await.is_err() {
                return std::future::pending().await;
            }
            *g.borrow()
        }
        None => std::future::pending().await,
    }
}

/// Events left on a relay outside the pool (someone else's): one connection, sent, closed after
/// the relay answered each or `wait` passed. The ids it took.
pub async fn publish_once(url: &str, events: &[Event], wait: Duration) -> Vec<String> {
    let mut taken = Vec::new();
    let conn = tokio::time::timeout(Duration::from_secs(10), tokio_tungstenite::connect_async(url)).await;
    let Ok(Ok((ws, _))) = conn else {
        log::debug!("relay {url}: one-off connect failed");
        return taken;
    };
    let (mut write, mut read) = ws.split();
    for e in events {
        if write.send(Message::Text(event_json(e).into())).await.is_err() {
            return taken;
        }
    }
    let ids: HashSet<String> = events.iter().map(|e| e.id.to_hex()).collect();
    let mut answered = 0usize;
    let deadline = tokio::time::Instant::now() + wait;
    while answered < ids.len() {
        let next = tokio::time::timeout_at(deadline, read.next()).await;
        match next {
            Ok(Some(Ok(Message::Text(t)))) => {
                if let Some(RelayEvent::Ok { id, accepted, message, .. }) = parse(0, t.as_str()) {
                    if ids.contains(&id) {
                        answered += 1;
                        if accepted || message.starts_with("duplicate") {
                            taken.push(id);
                        }
                    }
                }
            }
            Ok(Some(Ok(_))) => {}
            _ => break,
        }
    }
    let _ = write.close().await;
    taken
}

fn parse(relay: usize, text: &str) -> Option<RelayEvent> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let a = v.as_array()?;
    match a.first()?.as_str()? {
        "EVENT" => {
            let sub = a.get(1)?.as_str()?.to_string();
            let event: Event = serde_json::from_value(a.get(2)?.clone()).ok()?;
            Some(RelayEvent::Event { relay, sub, event: Box::new(event) })
        }
        "EOSE" => Some(RelayEvent::Eose { relay, sub: a.get(1)?.as_str()?.to_string() }),
        "OK" => Some(RelayEvent::Ok {
            relay,
            id: a.get(1)?.as_str()?.to_string(),
            accepted: a.get(2)?.as_bool()?,
            message: a.get(3).and_then(|m| m.as_str()).unwrap_or("").to_string(),
        }),
        "CLOSED" => Some(RelayEvent::Closed {
            relay,
            sub: a.get(1)?.as_str()?.to_string(),
            message: a.get(2).and_then(|m| m.as_str()).unwrap_or("").to_string(),
        }),
        "NOTICE" => {
            log::debug!("relay {relay} notice: {}", a.get(1).and_then(|m| m.as_str()).unwrap_or(""));
            None
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_relay_messages() {
        let k = Keys::generate();
        let ev = EventBuilder::new(Kind::TextNote, "x").finalize(&k).unwrap();
        let text = format!("[\"EVENT\",\"s1\",{}]", ev.as_json());
        match parse(0, &text) {
            Some(RelayEvent::Event { sub, event, .. }) => {
                assert_eq!(sub, "s1");
                assert_eq!(event.id, ev.id);
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(parse(1, r#"["OK","ab",true,""]"#), Some(RelayEvent::Ok { accepted: true, .. })));
        assert!(matches!(parse(1, r#"["EOSE","q"]"#), Some(RelayEvent::Eose { .. })));
        let req = req_json("s", &[Filter::new().kind(Kind::GiftWrap)]);
        assert!(req.starts_with("[\"REQ\",\"s\",{"));
    }

    #[tokio::test]
    async fn backups_wait_until_asked() {
        let (pool, _events) = Pool::start(&Handle::current(), vec!["wss://a.invalid".into()], &["wss://a.invalid/", "wss://b.invalid"]);
        assert_eq!(pool.urls().len(), 2);
        assert_eq!(pool.own_urls().len(), 1);
        assert_eq!(pool.status().len(), 1);
        assert_eq!(pool.active(), 1);
        pool.set_backups(true);
        assert!(pool.backups_on());
        let st = pool.status();
        assert_eq!(st.len(), 2);
        assert!(st[1].backup && !st[0].backup);
    }
}

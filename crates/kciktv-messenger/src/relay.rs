//! A small Nostr relay pool (NIP-01 over WebSockets): one task per relay that resends every open
//! subscription after each (re)connect and reconnects with a backoff from 1 s up to a minute.

use futures_util::{SinkExt, StreamExt};
use nostr::prelude::*;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::runtime::Handle;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;

/// Free public relays every client starts with.
pub const DEFAULT_RELAYS: &[&str] = &["wss://relay.damus.io", "wss://nos.lol", "wss://relay.primal.net", "wss://nostr.oxtr.dev"];
/// The first defaults: a list that still has them all gets the ones added since.
pub const FIRST_RELAYS: &[&str] = &["wss://relay.damus.io", "wss://nos.lol", "wss://relay.primal.net"];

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
    senders: Vec<UnboundedSender<String>>,
    subs: Arc<Mutex<HashMap<String, String>>>,
    up: Arc<Vec<AtomicBool>>,
    tasks: Vec<JoinHandle<()>>,
}

impl Pool {
    pub fn start(handle: &Handle, urls: Vec<String>) -> (Pool, UnboundedReceiver<RelayEvent>) {
        let (out, events) = unbounded_channel();
        let subs = Arc::new(Mutex::new(HashMap::new()));
        let up = Arc::new((0..urls.len()).map(|_| AtomicBool::new(false)).collect::<Vec<_>>());
        let mut senders = Vec::new();
        let mut tasks = Vec::new();
        for (i, url) in urls.iter().enumerate() {
            let (tx, rx) = unbounded_channel();
            senders.push(tx);
            tasks.push(handle.spawn(run(i, url.clone(), rx, subs.clone(), up.clone(), out.clone())));
        }
        (Pool { urls, senders, subs, up, tasks }, events)
    }

    pub fn urls(&self) -> &[String] {
        &self.urls
    }

    pub fn connected(&self) -> usize {
        self.up.iter().filter(|u| u.load(Ordering::Relaxed)).count()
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
) {
    let mut pause = 1u64;
    loop {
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
}

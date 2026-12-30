//! The viewer presence socket (websockets.kick.com): a channel handshake every 15 s, a watch
//! event every 2 min while a livestream is known, a ping every 30 s, and reconnects with backoff
//! forever, asking the app for a fresh token before each one.

use super::socket;
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::runtime::Handle;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::task::AbortHandle;
use tokio::time::MissedTickBehavior;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

pub const VIEWER_WS_URL: &str = "wss://websockets.kick.com/viewer/v1/connect";
pub const HANDSHAKE_INTERVAL_MS: u64 = 15_000;
pub const WATCH_EVENT_INTERVAL_MS: u64 = 120_000;
/// Both the `{"type":"ping"}` frame and the websocket-level ping (OkHttp's pingInterval).
pub const PING_INTERVAL_MS: u64 = 30_000;
pub const BASE_RECONNECT_DELAY_MS: u64 = 1000;
pub const MAX_RECONNECT_DELAY_MS: u64 = 8000;

pub const PING_FRAME: &str = r#"{"type":"ping"}"#;

/// The attempt counter is capped at 10 for the shift; retries never stop.
pub fn reconnect_delay_ms(attempt: u32) -> u64 {
    (BASE_RECONNECT_DELAY_MS << attempt.min(10)).min(MAX_RECONNECT_DELAY_MS)
}

pub fn viewer_url(token: &str) -> String {
    format!("{VIEWER_WS_URL}?token={token}")
}

fn js(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into())
}

/// A number when it parses as one (Long), the string otherwise.
fn id_value(id: &str) -> String {
    match id.parse::<i64>() {
        Ok(n) => n.to_string(),
        Err(_) => js(id),
    }
}

pub fn handshake_frame(channel_id: &str) -> String {
    format!(r#"{{"type":"channel_handshake","data":{{"message":{{"channelId":{}}}}}}}"#, js(channel_id))
}

pub fn watch_event_frame(channel_id: &str, livestream_id: &str) -> String {
    format!(
        r#"{{"type":"user_event","data":{{"message":{{"name":"tracking.user.watch.livestream","channel_id":{},"livestream_id":{}}}}}}}"#,
        id_value(channel_id),
        id_value(livestream_id)
    )
}

/// `{event, data}` of a server message; data as text (objects as JSON); none without an event.
pub fn parse_viewer_message(text: &str) -> Option<(String, String)> {
    let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(text) else { return None };
    let opt_string = |key: &str| match obj.get(key) {
        None => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(v) => v.to_string(),
    };
    let event = opt_string("event");
    if event.is_empty() {
        return None;
    }
    Some((event, opt_string("data")))
}

/// What the viewer socket tells the app. Called on the connection's runtime threads.
pub trait ViewerListener: Send + Sync {
    fn on_connection_state(&self, connected: bool, first_connection: bool);
    fn on_event(&self, event: String, data: String);
    /// Before a reconnect. Return true when the app will answer with
    /// [`ViewerClient::provide_token`]; false reuses the last token.
    fn on_token_request(&self, request_id: u64, channel_id: String, livestream_id: Option<String>) -> bool;
}

/// The viewer socket. Dropping it disconnects.
pub struct ViewerClient {
    inner: Arc<Inner>,
}

struct Inner {
    rt: Handle,
    listener: Arc<dyn ViewerListener>,
    should_reconnect: AtomicBool,
    st: Mutex<State>,
}

#[derive(Default)]
struct State {
    token: Option<String>,
    channel_id: Option<String>,
    livestream_id: Option<String>,
    reconnect_attempt: u32,
    reconnect: Option<AbortHandle>,
    is_connected: bool,
    has_ever_connected: bool,
    generation: u64,
    socket: Option<UnboundedSender<Message>>,
    socket_task: Option<AbortHandle>,
    loops: Vec<AbortHandle>,
    token_request: u64,
}

impl State {
    fn send(&self, frame: String) {
        if let Some(tx) = &self.socket {
            let _ = tx.send(Message::text(frame));
        }
    }

    fn stop_loops(&mut self) {
        for h in self.loops.drain(..) {
            h.abort();
        }
    }
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.st.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn connect(self: &Arc<Self>, token: String, channel_id: String, livestream_id: Option<String>) {
        let mut st = self.lock();
        st.token = Some(token.clone());
        st.channel_id = Some(channel_id.clone());
        st.livestream_id = livestream_id.clone();
        self.should_reconnect.store(true, Ordering::SeqCst);
        if let Some(h) = st.reconnect.take() {
            h.abort();
        }
        // Close the existing socket, if any, but keep reconnecting.
        Self::close_socket(&mut st);
        st.generation += 1;
        let generation_id = st.generation;
        let (tx, rx) = unbounded_channel();
        st.socket = Some(tx);
        let me = self.clone();
        let task = self.rt.spawn(async move { me.run(generation_id, token, channel_id, livestream_id, rx).await });
        st.socket_task = Some(task.abort_handle());
    }

    fn close_socket(st: &mut State) {
        st.stop_loops();
        if let Some(tx) = st.socket.take() {
            let _ = tx.send(Message::Close(Some(CloseFrame { code: CloseCode::Normal, reason: "Disconnecting".into() })));
        }
        st.socket_task = None;
        st.is_connected = false;
    }

    async fn run(
        self: Arc<Self>,
        generation_id: u64,
        token: String,
        channel_id: String,
        livestream_id: Option<String>,
        mut rx: tokio::sync::mpsc::UnboundedReceiver<Message>,
    ) {
        let mut ws = match socket::open(&viewer_url(&token), &[]).await {
            Ok(ws) => ws,
            Err(e) => {
                log::error!("Viewer WS Failed: {e}");
                self.on_down(generation_id);
                return;
            }
        };

        let first = {
            let mut st = self.lock();
            if st.generation != generation_id {
                return;
            }
            st.is_connected = true;
            st.reconnect_attempt = 0;
            !st.has_ever_connected
        };
        log::debug!("Viewer WS Connected");
        self.listener.on_connection_state(true, first);
        {
            let mut st = self.lock();
            st.has_ever_connected = true;
            if st.generation == generation_id {
                self.start_loops(&mut st, channel_id, livestream_id);
            }
        }

        // OkHttp's ping: a ping still unanswered at the next one fails the socket.
        let mut ping = tokio::time::interval_at(
            tokio::time::Instant::now() + Duration::from_millis(PING_INTERVAL_MS),
            Duration::from_millis(PING_INTERVAL_MS),
        );
        let mut awaiting_pong = false;
        loop {
            tokio::select! {
                incoming = ws.next() => match incoming {
                    Some(Ok(Message::Text(text))) => {
                        if self.lock().generation != generation_id {
                            continue;
                        }
                        if let Some((event, data)) = parse_viewer_message(text.as_str()) {
                            self.listener.on_event(event, data);
                        }
                    }
                    Some(Ok(Message::Pong(_))) => awaiting_pong = false,
                    Some(Ok(Message::Close(frame))) => {
                        log::debug!("Viewer WS Closed: {}", frame.map(|f| f.reason.to_string()).unwrap_or_default());
                    }
                    Some(Ok(_)) => {}
                    Some(Err(e)) => {
                        log::error!("Viewer WS Failed: {e}");
                        break;
                    }
                    None => break,
                },
                out = rx.recv() => match out {
                    Some(msg) => {
                        let closing = matches!(msg, Message::Close(_));
                        if let Err(e) = ws.send(msg).await {
                            log::error!("Viewer WS Failed: {e}");
                            break;
                        }
                        if closing {
                            return;
                        }
                    }
                    None => return,
                },
                _ = ping.tick() => {
                    if awaiting_pong {
                        log::error!("Viewer WS Failed: sent ping but didn't receive pong within {PING_INTERVAL_MS}ms");
                        break;
                    }
                    if ws.send(Message::Ping(Default::default())).await.is_err() {
                        break;
                    }
                    awaiting_pong = true;
                }
            }
        }
        self.on_down(generation_id);
    }

    fn start_loops(self: &Arc<Self>, st: &mut State, channel_id: String, livestream_id: Option<String>) {
        st.stop_loops();
        let me = self.clone();
        let ch = channel_id.clone();
        st.loops.push(Self::every(&self.rt, Duration::ZERO, HANDSHAKE_INTERVAL_MS, move || {
            me.lock().send(handshake_frame(&ch));
            log::debug!("Handshake sent for channel: {ch}");
        }));
        if let Some(ls) = livestream_id {
            let me = self.clone();
            st.loops.push(Self::every(&self.rt, Duration::ZERO, WATCH_EVENT_INTERVAL_MS, move || {
                me.lock().send(watch_event_frame(&channel_id, &ls));
                log::debug!("Watch event sent for livestream: {ls}");
            }));
        }
        let me = self.clone();
        st.loops.push(Self::every(&self.rt, Duration::from_millis(PING_INTERVAL_MS), PING_INTERVAL_MS, move || {
            me.lock().send(PING_FRAME.to_string());
        }));
    }

    /// Fixed delay between runs: missed ticks are delayed, not burst.
    fn every(rt: &Handle, first: Duration, period_ms: u64, mut f: impl FnMut() + Send + 'static) -> AbortHandle {
        rt.spawn(async move {
            let mut interval =
                tokio::time::interval_at(tokio::time::Instant::now() + first, Duration::from_millis(period_ms));
            interval.set_missed_tick_behavior(MissedTickBehavior::Delay);
            loop {
                interval.tick().await;
                f();
            }
        })
        .abort_handle()
    }

    /// The socket of `generation_id` failed or closed: report it and reconnect.
    fn on_down(self: &Arc<Self>, generation_id: u64) {
        {
            let mut st = self.lock();
            if st.generation != generation_id {
                return;
            }
            st.is_connected = false;
            st.stop_loops();
            st.socket = None;
            st.socket_task = None;
        }
        self.listener.on_connection_state(false, false);
        self.schedule_reconnect();
    }

    fn schedule_reconnect(self: &Arc<Self>) {
        if !self.should_reconnect.load(Ordering::SeqCst) {
            log::debug!("Reconnect disabled, not scheduling");
            return;
        }
        let mut st = self.lock();
        let Some(channel_id) = st.channel_id.clone() else {
            log::warn!("Cannot reconnect: missing channelId");
            return;
        };
        let delay = reconnect_delay_ms(st.reconnect_attempt);
        st.reconnect_attempt += 1;
        let attempt = st.reconnect_attempt;
        log::debug!("Scheduling reconnect attempt {attempt} in {delay}ms");
        let me = self.clone();
        let handle = self
            .rt
            .spawn(async move {
                tokio::time::sleep(Duration::from_millis(delay)).await;
                let (request_id, livestream_id, token) = {
                    let mut st = me.lock();
                    st.reconnect = None;
                    if !me.should_reconnect.load(Ordering::SeqCst) || st.is_connected {
                        return;
                    }
                    st.token_request += 1;
                    (st.token_request, st.livestream_id.clone(), st.token.clone())
                };
                log::debug!("Attempting viewer WS reconnect (attempt {attempt})");
                // A fresh token when the app gives one, else the stored one.
                if me.listener.on_token_request(request_id, channel_id.clone(), livestream_id.clone()) {
                    return;
                }
                match token {
                    Some(token) => me.connect(token, channel_id, livestream_id),
                    None => log::warn!("No token available for reconnect"),
                }
            })
            .abort_handle();
        if let Some(old) = st.reconnect.replace(handle) {
            old.abort();
        }
    }

    fn provide_token(self: &Arc<Self>, request_id: u64, token: Option<String>) {
        let (channel_id, livestream_id) = {
            let st = self.lock();
            if st.token_request != request_id {
                return;
            }
            match st.channel_id.clone() {
                Some(ch) => (ch, st.livestream_id.clone()),
                None => return,
            }
        };
        match token {
            Some(token) => {
                if self.should_reconnect.load(Ordering::SeqCst) && !self.lock().is_connected {
                    self.connect(token, channel_id, livestream_id);
                }
            }
            None => {
                log::warn!("Token refresh failed, scheduling another retry");
                self.schedule_reconnect();
            }
        }
    }

    fn disconnect(&self) {
        self.should_reconnect.store(false, Ordering::SeqCst);
        let mut st = self.lock();
        if let Some(h) = st.reconnect.take() {
            h.abort();
        }
        st.token = None;
        st.channel_id = None;
        st.livestream_id = None;
        st.generation += 1;
        Self::close_socket(&mut st);
    }
}

impl ViewerClient {
    pub fn new(rt: Handle, listener: Arc<dyn ViewerListener>) -> Self {
        ViewerClient {
            inner: Arc::new(Inner {
                rt,
                listener,
                should_reconnect: AtomicBool::new(true),
                st: Mutex::new(State::default()),
            }),
        }
    }

    /// Opens the socket for `channel_id` (closing any open one) and keeps it up.
    pub fn connect(&self, token: String, channel_id: String, livestream_id: Option<String>) {
        self.inner.connect(token, channel_id, livestream_id);
    }

    /// The answer to [`ViewerListener::on_token_request`]; none schedules another retry.
    pub fn provide_token(&self, request_id: u64, token: Option<String>) {
        self.inner.provide_token(request_id, token);
    }

    /// Closes the socket and stops reconnecting; nothing is reported afterwards.
    pub fn disconnect(&self) {
        self.inner.disconnect();
    }

    pub fn is_connected(&self) -> bool {
        self.inner.lock().is_connected
    }
}

impl Drop for ViewerClient {
    fn drop(&mut self) {
        self.inner.disconnect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames() {
        assert_eq!(handshake_frame("123"), r#"{"type":"channel_handshake","data":{"message":{"channelId":"123"}}}"#);
        assert_eq!(
            watch_event_frame("123", "456"),
            r#"{"type":"user_event","data":{"message":{"name":"tracking.user.watch.livestream","channel_id":123,"livestream_id":456}}}"#
        );
        assert_eq!(
            watch_event_frame("abc", "x1"),
            r#"{"type":"user_event","data":{"message":{"name":"tracking.user.watch.livestream","channel_id":"abc","livestream_id":"x1"}}}"#
        );
        assert_eq!(viewer_url("t.k"), "wss://websockets.kick.com/viewer/v1/connect?token=t.k");
    }

    #[test]
    fn messages() {
        assert_eq!(
            parse_viewer_message(r#"{"event":"App\\Events\\PollUpdateEvent","data":"{\"a\":1}"}"#),
            Some(("App\\Events\\PollUpdateEvent".into(), r#"{"a":1}"#.into()))
        );
        assert_eq!(parse_viewer_message(r#"{"event":"E","data":{"a":1}}"#), Some(("E".into(), r#"{"a":1}"#.into())));
        assert_eq!(parse_viewer_message(r#"{"event":"E"}"#), Some(("E".into(), String::new())));
        assert_eq!(parse_viewer_message(r#"{"type":"pong"}"#), None);
        assert_eq!(parse_viewer_message("[]"), None);
    }

    #[test]
    fn backoff_never_gives_up() {
        let delays: Vec<u64> = [0, 1, 2, 3, 4, 50].into_iter().map(reconnect_delay_ms).collect();
        assert_eq!(delays, [1000, 2000, 4000, 8000, 8000, 8000]);
    }
}

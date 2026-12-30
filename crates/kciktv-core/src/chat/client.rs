//! Centrifugo client for Kick's realtime service: replays the wanted subscriptions on every
//! (re)open, refreshes expiring tokens and reconnects with backoff. Every socket gets a
//! generation; work started for an older one is dropped.

use super::channels::*;
use super::protocol::{self, Frame, Publication, Push, Reply};
use super::socket;
use crate::http::HttpClient;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::runtime::Handle;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::task::AbortHandle;
use tokio_tungstenite::tungstenite::Message;

pub const MAX_RECONNECT_ATTEMPTS: u32 = 10;
pub const BASE_RECONNECT_DELAY_MS: u64 = 1000;
pub const MAX_RECONNECT_DELAY_MS: u64 = 8000;
/// No frame within the server ping interval plus this means the socket is dead.
pub const SERVER_PING_GRACE_MS: u64 = 15_000;
pub const WATCHDOG_INTERVAL_MS: u64 = 10_000;

const ORIGIN: (&str, &str) = ("Origin", "https://kick.com");

/// 1 s, 2 s, 4 s, then 8 s.
pub fn reconnect_delay_ms(attempt: u32) -> u64 {
    (BASE_RECONNECT_DELAY_MS << attempt.min(10)).min(MAX_RECONNECT_DELAY_MS)
}

/// What the chat connection tells the app. Called on the connection's runtime threads.
pub trait ChatListener: Send + Sync {
    /// The signed-in user's token (without `Bearer `), or none for a guest.
    fn auth_token(&self) -> Option<String>;
    /// The signed-in user's id, 0 when unknown.
    fn user_id(&self) -> i64;
    fn on_connected(&self);
    /// Only after the connection was up.
    fn on_disconnected(&self, reason: String);
    fn on_reconnecting(&self, attempt: u32, max_attempts: u32);
    fn on_max_retries_reached(&self);
    /// A subscription succeeded (also after every reconnect).
    fn on_subscribed(&self, channel: String);
    /// One Kick event, in the order the server sent them.
    fn on_event(&self, event: Publication);
}

/// The chat connection. Dropping it disconnects.
pub struct ChatClient {
    inner: Arc<Inner>,
}

struct Inner {
    rt: Handle,
    http: &'static HttpClient,
    listener: Arc<dyn ChatListener>,
    /// Guests need a stable client id for the lifetime of this connection.
    guest_client_id: String,
    /// Cleared by disconnect() to stop reconnecting and drop late frames.
    should_reconnect: AtomicBool,
    connected: AtomicBool,
    st: Mutex<State>,
}

struct State {
    ws_url: Option<String>,
    /// Wanted subscriptions, replayed onto every new socket.
    public: Vec<String>,
    private: Vec<String>,
    chatroom_id: Option<i64>,
    channel_id: Option<i64>,
    tv_setup_uuid: Option<String>,
    livestream_id: Option<i64>,

    /// Bumped whenever a socket is opened or torn down.
    generation: u64,
    /// The open socket's outgoing queue.
    socket: Option<UnboundedSender<Message>>,
    connecting: bool,
    reconnect_attempt: u32,
    reconnect: Option<AbortHandle>,

    command_id: u32,
    connect_command_id: Option<i64>,
    /// Command id -> channel for in-flight subscribe / sub_refresh commands.
    pending_subscribes: HashMap<i64, String>,
    pending_sub_refreshes: HashMap<i64, String>,
    pending_connection_refreshes: HashSet<i64>,

    server_ping_ms: u64,
    last_frame_at: Option<Instant>,
    watchdog: Option<AbortHandle>,
    connection_refresh: Option<AbortHandle>,
    sub_refreshes: HashMap<String, AbortHandle>,
    /// Token fetches and the socket task: cancelled by disconnect().
    scope: Vec<AbortHandle>,
}

impl State {
    fn next_id(&mut self) -> u32 {
        self.command_id += 1;
        self.command_id
    }

    fn send(&self, frame: String) -> bool {
        match &self.socket {
            Some(tx) => tx.send(Message::text(frame)).is_ok(),
            None => false,
        }
    }

    fn subscribe_command(&mut self, channel: &str, token: Option<&str>) -> String {
        let id = self.next_id();
        self.pending_subscribes.insert(id as i64, channel.to_string());
        protocol::subscribe_command(id, channel, token)
    }

    fn clear_session(&mut self) {
        abort(self.watchdog.take());
        abort(self.connection_refresh.take());
        for (_, h) in self.sub_refreshes.drain() {
            h.abort();
        }
        self.pending_subscribes.clear();
        self.pending_sub_refreshes.clear();
        self.pending_connection_refreshes.clear();
        self.connect_command_id = None;
    }
}

fn abort(handle: Option<AbortHandle>) {
    if let Some(h) = handle {
        h.abort();
    }
}

fn add_unique(set: &mut Vec<String>, channel: &str) -> bool {
    if set.iter().any(|c| c == channel) {
        return false;
    }
    set.push(channel.to_string());
    true
}

fn remove(set: &mut Vec<String>, channel: &str) -> bool {
    let before = set.len();
    set.retain(|c| c != channel);
    set.len() != before
}

enum ReplyKind {
    Connect,
    Subscribe(String),
    SubRefresh(String),
    Refresh,
    Other,
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.st.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn is_connected(&self) -> bool {
        self.connected.load(Ordering::SeqCst)
    }

    fn should_reconnect(&self) -> bool {
        self.should_reconnect.load(Ordering::SeqCst)
    }

    fn spawn_scoped(&self, fut: impl Future<Output = ()> + Send + 'static) {
        let handle = self.rt.spawn(fut).abort_handle();
        let mut st = self.lock();
        st.scope.retain(|h| !h.is_finished());
        st.scope.push(handle);
    }

    fn auth_header(&self) -> Option<String> {
        self.listener.auth_token().filter(|t| !t.trim().is_empty()).map(|t| format!("Bearer {t}"))
    }

    fn client_id(&self) -> String {
        let user_id = self.listener.user_id();
        if self.auth_header().is_some() && user_id > 0 { user_id.to_string() } else { self.guest_client_id.clone() }
    }

    /// Asks Kick which realtime server to use; falls back to the known default.
    async fn resolve_url(&self) -> String {
        if let Some(url) = self.lock().ws_url.clone() {
            return url;
        }
        let req = protocol::connection_lookup_request(self.auth_header().as_deref(), &self.client_id());
        let url = match self.http.send(req).await {
            Ok(r) if r.is_success() => protocol::parse_connection_url(&r.body),
            Ok(_) => None,
            Err(e) => {
                log::warn!("Realtime connection lookup failed: {e}");
                None
            }
        };
        let url = url.unwrap_or_else(|| protocol::DEFAULT_WS_URL.to_string());
        self.lock().ws_url = Some(url.clone());
        url
    }

    async fn fetch_connection_token(&self) -> Option<String> {
        let auth = self.auth_header();
        let token = self.request_connection_token(auth.as_deref(), &self.client_id()).await;
        // Fall back to a guest token if the user token is rejected.
        if token.is_none() && auth.is_some() {
            return self.request_connection_token(None, &self.guest_client_id).await;
        }
        token
    }

    async fn request_connection_token(&self, auth: Option<&str>, client_id: &str) -> Option<String> {
        match self.http.send(protocol::connection_token_request(auth, client_id)).await {
            Ok(r) => {
                let token = if r.is_success() { protocol::parse_token(&r.body) } else { None };
                if token.is_none() {
                    log::warn!("Connection token request failed: HTTP {}", r.status);
                }
                token
            }
            Err(e) => {
                log::warn!("Connection token request failed: {e}");
                None
            }
        }
    }

    async fn fetch_channel_token(&self, channel: &str) -> Option<String> {
        let auth = self.auth_header()?;
        match self.http.send(protocol::channel_token_request(&auth, channel)).await {
            Ok(r) => {
                let token = if r.is_success() { protocol::parse_token(&r.body) } else { None };
                if token.is_none() {
                    log::warn!("Channel token for {channel} failed: HTTP {}", r.status);
                }
                token
            }
            Err(e) => {
                log::warn!("Channel token for {channel} failed: {e}");
                None
            }
        }
    }

    fn open_connection(self: &Arc<Self>) {
        let generation_id = {
            let mut st = self.lock();
            if self.is_connected() || st.connecting || st.socket.is_some() {
                return;
            }
            abort(st.reconnect.take());
            st.connecting = true;
            st.generation += 1;
            st.generation
        };
        let me = self.clone();
        self.spawn_scoped(async move { me.run_connection(generation_id).await });
    }

    async fn run_connection(self: Arc<Self>, generation_id: u64) {
        let url = self.resolve_url().await;
        let token = self.fetch_connection_token().await;
        if generation_id != self.lock().generation || !self.should_reconnect() {
            return;
        }
        let Some(token) = token else {
            self.handle_down(generation_id, "no connection token");
            return;
        };
        let (tx, mut rx) = unbounded_channel::<Message>();
        {
            let mut st = self.lock();
            if st.generation != generation_id {
                return;
            }
            st.socket = Some(tx);
        }
        let mut ws = match socket::open(&url, &[ORIGIN]).await {
            Ok(ws) => ws,
            Err(e) => {
                log::error!("WebSocket error: {e}");
                self.handle_down(generation_id, &format!("failure {e}"));
                return;
            }
        };

        let id = {
            let mut st = self.lock();
            if st.generation != generation_id {
                return;
            }
            log::debug!("WebSocket opened, sending connect");
            st.last_frame_at = Some(Instant::now());
            let id = st.next_id();
            st.connect_command_id = Some(id as i64);
            id
        };
        let mut reason = match ws.send(Message::text(protocol::connect_command(id, &token))).await {
            Ok(()) => None,
            Err(e) => Some(format!("failure {e}")),
        };

        let mut close_reason: Option<String> = None;
        while reason.is_none() {
            tokio::select! {
                incoming = ws.next() => match incoming {
                    Some(Ok(Message::Text(text))) => self.on_text(generation_id, text.as_str()),
                    Some(Ok(Message::Close(frame))) => {
                        // tungstenite answers the close; the stream ends next.
                        let (code, why) = frame.map(|f| (u16::from(f.code), f.reason.to_string())).unwrap_or((1005, String::new()));
                        log::debug!("WebSocket closing: {code} {why}");
                        close_reason = Some(format!("closed {code} {why}"));
                    }
                    Some(Ok(_)) => {}
                    Some(Err(e)) => reason = Some(close_reason.take().unwrap_or_else(|| format!("failure {e}"))),
                    None => reason = Some(close_reason.take().unwrap_or_else(|| "closed".into())),
                },
                out = rx.recv() => match out {
                    Some(msg) => {
                        if let Err(e) = ws.send(msg).await {
                            reason = Some(format!("failure {e}"));
                        }
                    }
                    // Torn down from our side: drop the socket without a close handshake.
                    None => return,
                },
            }
        }
        let reason = reason.unwrap_or_default();
        log::debug!("WebSocket down: {reason}");
        self.handle_down(generation_id, &reason);
    }

    /// Tears down the socket of `generation_id` and schedules a reconnect.
    fn handle_down(self: &Arc<Self>, generation_id: u64, reason: &str) {
        let was_connected = {
            let mut st = self.lock();
            if st.generation != generation_id {
                return;
            }
            st.generation += 1;
            st.socket = None;
            st.connecting = false;
            st.clear_session();
            self.connected.swap(false, Ordering::SeqCst)
        };
        log::debug!("Connection down: {reason}");
        if was_connected {
            self.listener.on_disconnected(reason.to_string());
        }
        self.schedule_reconnect();
    }

    fn schedule_reconnect(self: &Arc<Self>) {
        if !self.should_reconnect() {
            log::debug!("Reconnect disabled, not scheduling");
            return;
        }
        let next = {
            let mut st = self.lock();
            if st.reconnect_attempt >= MAX_RECONNECT_ATTEMPTS {
                None
            } else {
                let delay = reconnect_delay_ms(st.reconnect_attempt);
                st.reconnect_attempt += 1;
                Some((st.reconnect_attempt, delay))
            }
        };
        let Some((attempt, delay)) = next else {
            log::warn!("Max reconnect attempts reached, giving up");
            self.listener.on_max_retries_reached();
            return;
        };
        log::debug!("Scheduling reconnect attempt {attempt} in {delay}ms");
        self.listener.on_reconnecting(attempt, MAX_RECONNECT_ATTEMPTS);
        let me = self.clone();
        let handle = self
            .rt
            .spawn(async move {
                tokio::time::sleep(Duration::from_millis(delay)).await;
                me.lock().reconnect = None;
                if me.should_reconnect() && !me.is_connected() {
                    log::debug!("Attempting reconnect ({attempt}/{MAX_RECONNECT_ATTEMPTS})");
                    me.open_connection();
                }
            })
            .abort_handle();
        abort(self.lock().reconnect.replace(handle));
    }

    fn start_watchdog(self: &Arc<Self>, st: &mut State) {
        abort(st.watchdog.take());
        let me = self.clone();
        let handle = self.rt.spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(WATCHDOG_INTERVAL_MS)).await;
                if !me.is_connected() {
                    return;
                }
                let (stale, generation_id, limit) = {
                    let st = me.lock();
                    let limit = st.server_ping_ms + SERVER_PING_GRACE_MS;
                    let stale = st.last_frame_at.is_none_or(|t| t.elapsed() > Duration::from_millis(limit));
                    (stale, st.generation, limit)
                };
                if stale {
                    log::warn!("No server ping within {limit}ms, reconnecting");
                    // Dropping the queue ends the socket task: the socket is cancelled.
                    me.handle_down(generation_id, "ping timeout");
                    return;
                }
            }
        });
        st.watchdog = Some(handle.abort_handle());
    }

    fn on_text(self: &Arc<Self>, generation_id: u64, text: &str) {
        {
            let mut st = self.lock();
            if st.generation != generation_id || !self.should_reconnect() {
                return;
            }
            st.last_frame_at = Some(Instant::now());
        }
        for line in protocol::frame_lines(text) {
            self.handle_frame(generation_id, line);
        }
    }

    fn handle_frame(self: &Arc<Self>, generation_id: u64, line: &str) {
        let frame = match protocol::parse_frame(line) {
            Ok(f) => f,
            Err(e) => {
                log::error!("Error parsing frame: {e}");
                return;
            }
        };
        match frame {
            Frame::Ping => {
                self.lock().send(protocol::PONG.to_string());
            }
            Frame::Push(push) => self.handle_push(push),
            Frame::Ignored => {}
            Frame::Reply(reply) => {
                let kind = {
                    let mut st = self.lock();
                    if st.connect_command_id == Some(reply.id) {
                        ReplyKind::Connect
                    } else if let Some(ch) = st.pending_subscribes.remove(&reply.id) {
                        ReplyKind::Subscribe(ch)
                    } else if let Some(ch) = st.pending_sub_refreshes.remove(&reply.id) {
                        ReplyKind::SubRefresh(ch)
                    } else if st.pending_connection_refreshes.remove(&reply.id) {
                        ReplyKind::Refresh
                    } else {
                        ReplyKind::Other
                    }
                };
                match kind {
                    ReplyKind::Connect => self.handle_connect_reply(generation_id, &reply),
                    ReplyKind::Subscribe(channel) => self.handle_subscribe_reply(channel, &reply),
                    ReplyKind::SubRefresh(channel) => {
                        if reply.error.is_some() {
                            log::warn!("sub_refresh failed for {channel}: {}", reply.error_text());
                        } else {
                            self.schedule_sub_refresh(channel, reply.result("sub_refresh"));
                        }
                    }
                    ReplyKind::Refresh => {
                        if reply.error.is_some() {
                            log::warn!("Connection refresh failed: {}", reply.error_text());
                        } else {
                            self.schedule_connection_refresh(reply.result("refresh"));
                        }
                    }
                    ReplyKind::Other => {
                        if reply.error.is_some() {
                            log::warn!("Command {} failed: {}", reply.id, reply.error_text());
                        }
                    }
                }
            }
        }
    }

    fn handle_connect_reply(self: &Arc<Self>, generation_id: u64, reply: &Reply) {
        let Some(result) = reply.result("connect").filter(|_| reply.error.is_none()) else {
            log::error!("Connect rejected: {}", reply.error_text());
            self.handle_down(generation_id, "connect rejected");
            return;
        };
        log::debug!("Realtime connected (client {:?})", result.get("client").and_then(Value::as_str));
        let (batch, private) = {
            let mut st = self.lock();
            st.server_ping_ms = protocol::server_ping_ms(result);
            self.connected.store(true, Ordering::SeqCst);
            st.connecting = false;
            let public = st.public.clone();
            let batch: Vec<String> = public.iter().map(|c| st.subscribe_command(c, None)).collect();
            (batch, st.private.clone())
        };
        self.schedule_connection_refresh(Some(result));

        // Replay the wanted subscriptions, the public ones in one batched frame.
        if !batch.is_empty() {
            self.lock().send(batch.join("\n"));
        }
        for channel in private {
            self.subscribe_private(channel);
        }

        {
            let mut st = self.lock();
            st.reconnect_attempt = 0;
            self.start_watchdog(&mut st);
        }
        self.listener.on_connected();
    }

    fn handle_subscribe_reply(self: &Arc<Self>, channel: String, reply: &Reply) {
        if reply.error.is_some() {
            if reply.error_code() != Some(protocol::ERROR_ALREADY_SUBSCRIBED) {
                log::warn!("Subscribe to {channel} failed: {}", reply.error_text());
            }
            return;
        }
        log::debug!("Subscription succeeded to channel: {channel}");
        self.listener.on_subscribed(channel.clone());
        self.schedule_sub_refresh(channel, reply.result("subscribe"));
    }

    fn handle_push(self: &Arc<Self>, push: Push) {
        match push {
            Push::Publication(event) => self.listener.on_event(event),
            Push::Unsubscribe { channel, code } => {
                log::warn!("Server unsubscribed {channel:?} (code {code})");
                if let Some(channel) = channel.filter(|_| code >= protocol::UNSUBSCRIBE_RESUBSCRIBE_MIN) {
                    let me = self.clone();
                    self.spawn_scoped(async move {
                        tokio::time::sleep(Duration::from_millis(BASE_RECONNECT_DELAY_MS)).await;
                        me.resubscribe(&channel);
                    });
                }
            }
            // The close frame follows and drives the reconnect.
            Push::Disconnect { info, .. } => log::warn!("Server disconnect: {info}"),
            Push::Other { .. } => {}
        }
    }

    fn resubscribe(self: &Arc<Self>, channel: &str) {
        if !self.is_connected() {
            return;
        }
        let (public, private) = {
            let st = self.lock();
            (st.public.iter().any(|c| c == channel), st.private.iter().any(|c| c == channel))
        };
        if public {
            self.send_subscribe(channel, None);
        } else if private {
            self.subscribe_private(channel.to_string());
        }
    }

    fn send_subscribe(&self, channel: &str, token: Option<&str>) {
        let mut st = self.lock();
        if st.socket.is_none() || !self.is_connected() {
            return;
        }
        let frame = st.subscribe_command(channel, token);
        st.send(frame);
    }

    fn send_unsubscribe(&self, channel: &str) {
        let mut st = self.lock();
        abort(st.sub_refreshes.remove(channel));
        if st.socket.is_none() || !self.is_connected() {
            return;
        }
        let id = st.next_id();
        st.send(protocol::unsubscribe_command(id, channel));
    }

    /// Fetches a channel token and subscribes, unless the socket changed in the meantime.
    fn subscribe_private(self: &Arc<Self>, channel: String) {
        let generation_id = self.lock().generation;
        let me = self.clone();
        self.spawn_scoped(async move {
            let Some(token) = me.fetch_channel_token(&channel).await else { return };
            if generation_id != me.lock().generation || !me.is_connected() {
                return;
            }
            if !me.lock().private.contains(&channel) {
                return;
            }
            me.send_subscribe(&channel, Some(&token));
        });
    }

    fn schedule_connection_refresh(self: &Arc<Self>, result: Option<&Map<String, Value>>) {
        let Some(ttl) = protocol::expiring_ttl(result) else { return };
        let generation_id = self.lock().generation;
        let me = self.clone();
        let handle = self
            .rt
            .spawn(async move {
                tokio::time::sleep(Duration::from_millis(protocol::refresh_delay_ms(ttl))).await;
                let Some(token) = me.fetch_connection_token().await else { return };
                let mut st = me.lock();
                if generation_id != st.generation || !me.is_connected() || st.socket.is_none() {
                    return;
                }
                let id = st.next_id();
                st.pending_connection_refreshes.insert(id as i64);
                st.send(protocol::refresh_command(id, &token));
            })
            .abort_handle();
        abort(self.lock().connection_refresh.replace(handle));
    }

    fn schedule_sub_refresh(self: &Arc<Self>, channel: String, result: Option<&Map<String, Value>>) {
        let Some(ttl) = protocol::expiring_ttl(result) else { return };
        let generation_id = self.lock().generation;
        let me = self.clone();
        let ch = channel.clone();
        let handle = self
            .rt
            .spawn(async move {
                tokio::time::sleep(Duration::from_millis(protocol::refresh_delay_ms(ttl))).await;
                let Some(token) = me.fetch_channel_token(&ch).await else { return };
                let mut st = me.lock();
                if generation_id != st.generation || !me.is_connected() || st.socket.is_none() {
                    return;
                }
                let id = st.next_id();
                st.pending_sub_refreshes.insert(id as i64, ch.clone());
                st.send(protocol::sub_refresh_command(id, &ch, &token));
            })
            .abort_handle();
        abort(self.lock().sub_refreshes.insert(channel, handle));
    }

    fn add_public(&self, channels: &[String]) {
        for channel in channels {
            let added = add_unique(&mut self.lock().public, channel);
            if added {
                self.send_subscribe(channel, None);
            }
        }
    }

    fn remove_public(&self, channels: &[String]) {
        for channel in channels {
            let removed = remove(&mut self.lock().public, channel);
            if removed {
                self.send_unsubscribe(channel);
            }
        }
    }

    fn add_private(self: &Arc<Self>, channel: String) {
        if self.auth_header().is_none() {
            return;
        }
        let added = add_unique(&mut self.lock().private, &channel);
        if added && self.is_connected() {
            self.subscribe_private(channel);
        }
    }

    fn remove_private(&self, channel: &str) {
        let removed = remove(&mut self.lock().private, channel);
        if removed {
            self.send_unsubscribe(channel);
        }
    }

    fn unsubscribe_from_chat(&self) {
        let id = self.lock().chatroom_id;
        if let Some(id) = id {
            self.remove_public(&chat_channels(id));
            self.remove_private(&private_chatroom_channel(id));
            self.lock().chatroom_id = None;
        }
    }

    fn unsubscribe_from_channel_events(&self) {
        let id = self.lock().channel_id;
        if let Some(id) = id {
            let mut channels = channel_event_channels(id);
            channels.extend(prediction_channels(id));
            self.remove_public(&channels);
            self.lock().channel_id = None;
        }
    }

    fn disconnect(&self) {
        self.should_reconnect.store(false, Ordering::SeqCst);
        self.unsubscribe_from_chat();
        self.unsubscribe_from_channel_events();
        let livestream = self.lock().livestream_id.take();
        if let Some(id) = livestream {
            self.remove_private(&private_livestream_channel(id));
        }
        let mut st = self.lock();
        st.private.clear();
        st.generation += 1;
        for h in st.scope.drain(..) {
            h.abort();
        }
        abort(st.reconnect.take());
        st.clear_session();
        // Dropping the queue cancels the socket at once, so no late frame gets through.
        st.socket = None;
        st.connecting = false;
        self.connected.store(false, Ordering::SeqCst);
    }
}

impl ChatClient {
    /// `rt` runs the socket, timers and token fetches; `http` sends the token requests.
    pub fn new(rt: Handle, http: &'static HttpClient, listener: Arc<dyn ChatListener>) -> Self {
        let st = State {
            ws_url: None,
            public: Vec::new(),
            private: Vec::new(),
            chatroom_id: None,
            channel_id: None,
            tv_setup_uuid: None,
            livestream_id: None,
            generation: 0,
            socket: None,
            connecting: false,
            reconnect_attempt: 0,
            reconnect: None,
            command_id: 0,
            connect_command_id: None,
            pending_subscribes: HashMap::new(),
            pending_sub_refreshes: HashMap::new(),
            pending_connection_refreshes: HashSet::new(),
            server_ping_ms: protocol::DEFAULT_SERVER_PING_MS,
            last_frame_at: None,
            watchdog: None,
            connection_refresh: None,
            sub_refreshes: HashMap::new(),
            scope: Vec::new(),
        };
        ChatClient {
            inner: Arc::new(Inner {
                rt,
                http,
                listener,
                guest_client_id: socket::random_uuid(),
                should_reconnect: AtomicBool::new(true),
                connected: AtomicBool::new(false),
                st: Mutex::new(st),
            }),
        }
    }

    /// Connects to Kick's realtime service (no-op while connected or connecting).
    pub fn connect(&self) {
        self.inner.should_reconnect.store(true, Ordering::SeqCst);
        self.inner.open_connection();
    }

    /// A retry the user asked for: resets the attempt counter and connects now.
    pub fn manual_reconnect(&self) {
        self.inner.should_reconnect.store(true, Ordering::SeqCst);
        {
            let mut st = self.inner.lock();
            st.reconnect_attempt = 0;
            abort(st.reconnect.take());
        }
        self.inner.open_connection();
    }

    /// Closes the socket at once and stops reconnecting; chat, channel and private
    /// subscriptions are dropped (a TV setup subscription is kept).
    pub fn disconnect(&self) {
        self.inner.disconnect();
    }

    pub fn is_connected(&self) -> bool {
        self.inner.is_connected()
    }

    pub fn subscribe_to_chat(&self, chatroom_id: i64) {
        self.inner.lock().chatroom_id = Some(chatroom_id);
        self.inner.add_public(&chat_channels(chatroom_id));
    }

    /// Another chatroom's messages on the same connection, for a client following several at once (the
    /// desktop's chats list); the chat this client is for, if any, is left alone.
    pub fn watch_chatroom(&self, chatroom_id: i64) {
        self.inner.add_public(&[chat_v2_channel(chatroom_id)]);
    }

    /// Stops [`Self::watch_chatroom`].
    pub fn unwatch_chatroom(&self, chatroom_id: i64) {
        self.inner.remove_public(&[chat_v2_channel(chatroom_id)]);
    }

    pub fn subscribe_to_channel_events(&self, channel_id: i64) {
        self.inner.lock().channel_id = Some(channel_id);
        self.inner.add_public(&channel_event_channels(channel_id));
    }

    pub fn subscribe_to_predictions(&self, channel_id: i64) {
        self.inner.lock().channel_id = Some(channel_id);
        self.inner.add_public(&prediction_channels(channel_id));
    }

    /// Needs a login; the channel token is fetched here.
    pub fn subscribe_to_private_chatroom(&self, chatroom_id: i64) {
        self.inner.add_private(private_chatroom_channel(chatroom_id));
    }

    /// The activity feed's events of a channel; only its moderators get the token.
    pub fn subscribe_to_private_channel(&self, channel_id: i64) {
        self.inner.add_private(private_channel_channel(channel_id));
    }

    /// The signed-in user's feed: a followed channel going live. Needs a login.
    pub fn subscribe_to_userfeed(&self, user_id: i64) {
        self.inner.add_private(userfeed_channel(user_id));
    }

    pub fn subscribe_to_channel_points(&self, user_id: i64) {
        self.inner.add_private(channel_points_channel(user_id));
    }

    /// LivestreamUpdated events; replaces the previous livestream's subscription.
    pub fn subscribe_to_livestream(&self, livestream_id: i64) {
        let previous = self.inner.lock().livestream_id;
        if let Some(prev) = previous.filter(|p| *p != livestream_id) {
            self.inner.remove_private(&private_livestream_channel(prev));
        }
        self.inner.lock().livestream_id = Some(livestream_id);
        self.inner.add_private(private_livestream_channel(livestream_id));
    }

    pub fn subscribe_to_tv_setup(&self, uuid: &str) {
        self.inner.lock().tv_setup_uuid = Some(uuid.to_string());
        self.inner.add_public(&[tv_setup_channel(uuid)]);
    }

    pub fn unsubscribe_from_tv_setup(&self, uuid: &str) {
        self.inner.remove_public(&[tv_setup_channel(uuid)]);
        let mut st = self.inner.lock();
        if st.tv_setup_uuid.as_deref() == Some(uuid) {
            st.tv_setup_uuid = None;
        }
    }

    pub fn unsubscribe_from_only_chat(&self) {
        let id = self.inner.lock().chatroom_id;
        if let Some(id) = id {
            self.inner.remove_public(&[chat_v2_channel(id)]);
        }
    }

    pub fn subscribe_to_only_chat(&self) {
        let id = self.inner.lock().chatroom_id;
        if let Some(id) = id {
            self.inner.add_public(&[chat_v2_channel(id)]);
        }
    }

    pub fn unsubscribe_from_chat(&self) {
        self.inner.unsubscribe_from_chat();
    }

    pub fn unsubscribe_from_channel_events(&self) {
        self.inner.unsubscribe_from_channel_events();
    }

    /// The channels the connection keeps subscribed (public, then private).
    pub fn wanted_channels(&self) -> Vec<String> {
        let st = self.inner.lock();
        st.public.iter().chain(st.private.iter()).cloned().collect()
    }
}

impl Drop for ChatClient {
    fn drop(&mut self) {
        // Stops the tasks, which frees the listener.
        self.inner.disconnect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Quiet;
    impl ChatListener for Quiet {
        fn auth_token(&self) -> Option<String> {
            None
        }
        fn user_id(&self) -> i64 {
            0
        }
        fn on_connected(&self) {}
        fn on_disconnected(&self, _: String) {}
        fn on_reconnecting(&self, _: u32, _: u32) {}
        fn on_max_retries_reached(&self) {}
        fn on_subscribed(&self, _: String) {}
        fn on_event(&self, _: Publication) {}
    }

    #[test]
    fn backoff() {
        let delays: Vec<u64> = (0..6).map(reconnect_delay_ms).collect();
        assert_eq!(delays, [1000, 2000, 4000, 8000, 8000, 8000]);
    }

    #[tokio::test]
    async fn channel_bookkeeping_without_a_socket() {
        static HTTP: std::sync::LazyLock<HttpClient> = std::sync::LazyLock::new(HttpClient::new);
        let c = ChatClient::new(Handle::current(), &HTTP, Arc::new(Quiet));
        c.subscribe_to_chat(1);
        c.subscribe_to_chat(1);
        c.subscribe_to_channel_events(2);
        c.subscribe_to_predictions(2);
        c.subscribe_to_tv_setup("u");
        // Guests get no private channels.
        c.subscribe_to_private_chatroom(1);
        assert_eq!(
            c.wanted_channels(),
            ["chatrooms.1.v2", "chatrooms.1", "chatroom_1", "channel.2", "channel_2", "predictions-channel-2", "tv-setup-u"]
        );
        c.unsubscribe_from_only_chat();
        assert!(!c.wanted_channels().contains(&"chatrooms.1.v2".to_string()));
        c.subscribe_to_only_chat();
        assert_eq!(c.wanted_channels().last().unwrap(), "chatrooms.1.v2");
        c.disconnect();
        assert_eq!(c.wanted_channels(), ["tv-setup-u"]);
        assert!(!c.is_connected());
    }
}

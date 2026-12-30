//! The realtime sockets for Kotlin: `ChatSocket` (Kick's Centrifugo chat connection) and
//! `ViewerSocket` (viewer presence). Their listeners are called on the runtime's threads, one
//! socket's events in order; the Kotlin side moves to the main thread where it has to.

use kciktv_core::chat::{ChatClient, ChatListener, Publication, ViewerClient, ViewerListener};
use std::sync::{Arc, LazyLock};
use tokio::runtime::Runtime;

/// Runs the sockets, their timers and token fetches. UniFFI's async support only drives
/// awaited calls; these loops outlive every call, so they get their own runtime.
static RUNTIME: LazyLock<Runtime> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("kciktv-realtime")
        .enable_all()
        .build()
        .expect("realtime runtime")
});

/// What a `ChatSocket` reports.
#[uniffi::export(with_foreign)]
pub trait ChatSocketListener: Send + Sync {
    fn on_connected(&self);
    /// Only after the connection was up.
    fn on_disconnected(&self, reason: String);
    fn on_reconnecting(&self, attempt: i32, max_attempts: i32);
    fn on_max_retries_reached(&self);
    /// After every (re)connect too.
    fn on_subscribed(&self, channel: String);
    /// `event` is the short name (`App\\Events\\` dropped), `data` usually JSON text. Kick's duplicates and
    /// modelled events whose data doesn't decode are not passed on.
    fn on_event(&self, event: String, channel: Option<String>, data: Option<String>);
}

/// The signed-in user as Kotlin last handed it over (token without `Bearer `, id 0 when unknown).
#[derive(Default)]
struct Session {
    token: Option<String>,
    user_id: i64,
}

struct ChatBridge(Arc<dyn ChatSocketListener>, Arc<std::sync::RwLock<Session>>);

impl ChatListener for ChatBridge {
    fn auth_token(&self) -> Option<String> {
        self.1.read().ok().and_then(|s| s.token.clone())
    }
    fn user_id(&self) -> i64 {
        self.1.read().map(|s| s.user_id).unwrap_or(0)
    }
    fn on_connected(&self) {
        self.0.on_connected();
    }
    fn on_disconnected(&self, reason: String) {
        self.0.on_disconnected(reason);
    }
    fn on_reconnecting(&self, attempt: u32, max_attempts: u32) {
        self.0.on_reconnecting(attempt as i32, max_attempts as i32);
    }
    fn on_max_retries_reached(&self) {
        self.0.on_max_retries_reached();
    }
    fn on_subscribed(&self, channel: String) {
        self.0.on_subscribed(channel);
    }
    fn on_event(&self, event: Publication) {
        let data = event.data.as_deref().unwrap_or("");
        if let Some(name) = event.event.as_deref().and_then(|e| kciktv_core::chat::events::handled_event_name(e, data)) {
            self.0.on_event(name, event.channel, event.data);
        }
    }
}

/// Kick's chat connection; freeing it disconnects. Every change runs in order on the realtime runtime.
/// Kotlin pushes the token with [`ChatSocket::set_session`]: a foreign callback returning a string can
/// come back as a corrupt buffer ("RustBuffer length exceeds capacity" abort).
#[derive(uniffi::Object)]
pub struct ChatSocket {
    client: Arc<ChatClient>,
    ops: tokio::sync::mpsc::UnboundedSender<Op>,
    session: Arc<std::sync::RwLock<Session>>,
}

type Op = Box<dyn FnOnce(&ChatClient) + Send>;

impl ChatSocket {
    fn run(&self, op: impl FnOnce(&ChatClient) + Send + 'static) {
        let _ = self.ops.send(Box::new(op));
    }
}

#[uniffi::export]
impl ChatSocket {
    #[uniffi::constructor]
    pub fn new(listener: Arc<dyn ChatSocketListener>) -> Arc<Self> {
        let session = Arc::new(std::sync::RwLock::new(Session::default()));
        let bridge = ChatBridge(listener, session.clone());
        let client = Arc::new(ChatClient::new(RUNTIME.handle().clone(), crate::client(), Arc::new(bridge)));
        let (ops, mut rx) = tokio::sync::mpsc::unbounded_channel::<Op>();
        // Holds the client until the socket is gone and its queue is done; dropping it disconnects.
        let worker = client.clone();
        RUNTIME.spawn(async move {
            while let Some(op) = rx.recv().await {
                op(&worker);
            }
        });
        Arc::new(ChatSocket { client, ops, session })
    }

    /// The signed-in user (token without `Bearer `; none and 0 for a guest). Read on every
    /// connect and private subscription; set it before those, and again when the session changes.
    pub fn set_session(&self, token: Option<String>, user_id: i64) {
        if let Ok(mut s) = self.session.write() {
            s.token = token.filter(|t| !t.is_empty());
            s.user_id = user_id;
        }
    }

    pub fn connect(&self) {
        self.run(|c| c.connect());
    }

    pub fn manual_reconnect(&self) {
        self.run(|c| c.manual_reconnect());
    }

    pub fn disconnect(&self) {
        self.run(|c| c.disconnect());
    }

    pub fn is_connected(&self) -> bool {
        self.client.is_connected()
    }

    pub fn subscribe_to_chat(&self, chatroom_id: i64) {
        self.run(move |c| c.subscribe_to_chat(chatroom_id));
    }

    pub fn subscribe_to_channel_events(&self, channel_id: i64) {
        self.run(move |c| c.subscribe_to_channel_events(channel_id));
    }

    pub fn subscribe_to_predictions(&self, channel_id: i64) {
        self.run(move |c| c.subscribe_to_predictions(channel_id));
    }

    pub fn subscribe_to_private_chatroom(&self, chatroom_id: i64) {
        self.run(move |c| c.subscribe_to_private_chatroom(chatroom_id));
    }

    pub fn subscribe_to_channel_points(&self, user_id: i64) {
        self.run(move |c| c.subscribe_to_channel_points(user_id));
    }

    pub fn subscribe_to_livestream(&self, livestream_id: i64) {
        self.run(move |c| c.subscribe_to_livestream(livestream_id));
    }

    pub fn subscribe_to_tv_setup(&self, uuid: String) {
        self.run(move |c| c.subscribe_to_tv_setup(&uuid));
    }

    pub fn unsubscribe_from_tv_setup(&self, uuid: String) {
        self.run(move |c| c.unsubscribe_from_tv_setup(&uuid));
    }

    pub fn unsubscribe_from_only_chat(&self) {
        self.run(|c| c.unsubscribe_from_only_chat());
    }

    pub fn subscribe_to_only_chat(&self) {
        self.run(|c| c.subscribe_to_only_chat());
    }

    pub fn unsubscribe_from_chat(&self) {
        self.run(|c| c.unsubscribe_from_chat());
    }

    pub fn unsubscribe_from_channel_events(&self) {
        self.run(|c| c.unsubscribe_from_channel_events());
    }

    /// Another chatroom's messages on this connection (the Chats list follows several at once).
    pub fn watch_chatroom(&self, chatroom_id: i64) {
        self.run(move |c| c.watch_chatroom(chatroom_id));
    }

    pub fn unwatch_chatroom(&self, chatroom_id: i64) {
        self.run(move |c| c.unwatch_chatroom(chatroom_id));
    }

    /// The signed-in user's feed (a followed channel going live). Needs the session set.
    pub fn subscribe_to_userfeed(&self, user_id: i64) {
        self.run(move |c| c.subscribe_to_userfeed(user_id));
    }
}

/// A followed channel went live (Kick's `NotifyFollowersStreamHasStarted` on the user feed).
#[derive(uniffi::Record)]
pub struct StreamStarted {
    pub slug: String,
    pub username: String,
    pub title: String,
    pub profile_picture: Option<String>,
}

/// Reads a `NotifyFollowersStreamHasStarted` event's data; none when it isn't one.
#[uniffi::export]
pub fn parse_stream_started(data: String) -> Option<StreamStarted> {
    kciktv_core::chat::userfeed::parse_stream_started(&data).map(|s| StreamStarted {
        slug: s.slug,
        username: s.username,
        title: s.title,
        profile_picture: s.profile_picture,
    })
}

/// The event name a followed channel's going live arrives as.
#[uniffi::export]
pub fn stream_started_event() -> String {
    kciktv_core::chat::userfeed::STREAM_STARTED.to_string()
}

/// What a `ViewerSocket` reports.
#[uniffi::export(with_foreign)]
pub trait ViewerSocketListener: Send + Sync {
    fn on_connection_state(&self, connected: bool, first_connection: bool);
    fn on_event(&self, event: String, data: String);
    /// Before each reconnect. Return true and answer with `ViewerSocket.provideToken(requestId, …)`
    /// to reconnect with a fresh token; false reuses the last one.
    fn on_token_request(&self, request_id: u64, channel_id: String, livestream_id: Option<String>) -> bool;
}

struct ViewerBridge(Arc<dyn ViewerSocketListener>);

impl ViewerListener for ViewerBridge {
    fn on_connection_state(&self, connected: bool, first_connection: bool) {
        self.0.on_connection_state(connected, first_connection);
    }
    fn on_event(&self, event: String, data: String) {
        self.0.on_event(event, data);
    }
    fn on_token_request(&self, request_id: u64, channel_id: String, livestream_id: Option<String>) -> bool {
        self.0.on_token_request(request_id, channel_id, livestream_id)
    }
}

/// Kick's viewer presence socket. Freeing it disconnects.
#[derive(uniffi::Object)]
pub struct ViewerSocket {
    client: ViewerClient,
}

#[uniffi::export]
impl ViewerSocket {
    #[uniffi::constructor]
    pub fn new(listener: Arc<dyn ViewerSocketListener>) -> Arc<Self> {
        Arc::new(ViewerSocket { client: ViewerClient::new(RUNTIME.handle().clone(), Arc::new(ViewerBridge(listener))) })
    }

    pub fn connect(&self, token: String, channel_id: String, livestream_id: Option<String>) {
        self.client.connect(token, channel_id, livestream_id);
    }

    pub fn provide_token(&self, request_id: u64, token: Option<String>) {
        self.client.provide_token(request_id, token);
    }

    pub fn disconnect(&self) {
        self.client.disconnect();
    }

    pub fn is_connected(&self) -> bool {
        self.client.is_connected()
    }
}

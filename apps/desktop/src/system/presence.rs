//! Viewer presence: while signed in and watching live, the viewer socket stays connected for that channel (as
//! Android's `KickViewerWebSocket`), so Kick counts the watch time toward level, daily reward and drops.
//! Polls `Root::watching` every few seconds and follows it.

use crate::root::Root;
use crate::{system::rt, account::session};
use gpui::{App, WeakEntity};
use kciktv_core::chat::{ViewerClient, ViewerListener};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

const POLL: Duration = Duration::from_secs(4);
/// How often an offline (or between-streams) channel is checked again for a livestream id.
const RECHECK: Duration = Duration::from_secs(120);

/// What the socket is for: the channel and the account.
#[derive(Clone, PartialEq, Debug)]
struct Key {
    slug: String,
    epoch: u64,
}

struct Connected {
    key: Key,
    client: Arc<ViewerClient>,
    livestream_id: Option<i64>,
    checked: Instant,
}

struct Listener {
    client: Mutex<Weak<ViewerClient>>,
    slug: String,
}

impl ViewerListener for Listener {
    fn on_connection_state(&self, connected: bool, first: bool) {
        if connected {
            log::info!(
                "viewer presence: connected for {}{}",
                self.slug,
                if first { "" } else { " (again)" }
            );
        } else {
            log::debug!("viewer presence: disconnected from {}", self.slug);
        }
    }

    fn on_event(&self, event: String, _data: String) {
        log::trace!("viewer presence event {event}");
    }

    /// Each reconnect gets a fresh viewer token, as the app fetches one.
    fn on_token_request(
        &self,
        request_id: u64,
        _channel_id: String,
        _livestream_id: Option<String>,
    ) -> bool {
        let client = self.client.lock().unwrap().clone();
        rt::handle().spawn(async move {
            let token = match rt::api().viewer_token().await {
                Ok(t) => Some(t),
                Err(e) => {
                    log::warn!("viewer presence: no token: {e}");
                    None
                }
            };
            if let Some(client) = client.upgrade() {
                client.provide_token(request_id, token);
            }
        });
        true
    }
}

/// The channel's id and its current livestream's id (`None` while offline).
async fn lookup(slug: &str) -> Option<(i64, Option<i64>)> {
    let found = rt::spawn({
        let slug = slug.to_string();
        async move { rt::api().channel(&slug).await }
    })
    .await?;
    match found {
        Ok(channel) => Some((
            channel.id,
            channel.livestream.map(|l| l.id).filter(|id| *id != 0),
        )),
        Err(e) => {
            log::warn!("viewer presence for {slug}: {e}");
            None
        }
    }
}

/// A viewer token, then a client connected for the channel.
async fn open(
    slug: &str,
    channel_id: i64,
    livestream_id: Option<i64>,
) -> Option<Arc<ViewerClient>> {
    let token = match rt::spawn(async move { rt::api().viewer_token().await }).await? {
        Ok(t) => t,
        Err(e) => {
            log::warn!("viewer presence: no token: {e}");
            return None;
        }
    };
    let listener = Arc::new(Listener {
        client: Mutex::new(Weak::new()),
        slug: slug.to_string(),
    });
    let client = Arc::new(ViewerClient::new(rt::handle(), listener.clone()));
    *listener.client.lock().unwrap() = Arc::downgrade(&client);
    log::info!("viewer presence: {slug} (channel {channel_id}, livestream {livestream_id:?})");
    client.connect(
        token,
        channel_id.to_string(),
        livestream_id.map(|id| id.to_string()),
    );
    Some(client)
}

/// The live channel being watched while signed in.
fn wanted(root: &WeakEntity<Root>, cx: &App) -> Option<Key> {
    if !session::signed_in() {
        return None;
    }
    let root = root.upgrade()?;
    let slug = root.read(cx).watching()?.read(cx).slug().to_string();
    (!slug.is_empty()).then(|| Key {
        slug,
        epoch: session::epoch(),
    })
}

/// Starts following the player (once).
pub fn start(root: WeakEntity<Root>, cx: &mut App) {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    cx.spawn(async move |cx| {
        let mut current: Option<Connected> = None;
        let mut failed: Option<(Key, Instant)> = None;
        loop {
            cx.background_executor().timer(POLL).await;
            let Ok(want) = cx.update(|cx| wanted(&root, cx)) else {
                return;
            };
            let same = current.as_ref().map(|c| &c.key) == want.as_ref();
            if !same {
                if let Some(old) = current.take() {
                    log::info!("viewer presence: leaving {}", old.key.slug);
                    old.client.disconnect();
                }
            }
            let Some(key) = want else { continue };
            // An offline channel: check again now and then, and reconnect once it's live.
            let stale = current
                .as_ref()
                .is_some_and(|c| c.livestream_id.is_none() && c.checked.elapsed() >= RECHECK);
            if same && !stale {
                continue;
            }
            if failed
                .as_ref()
                .is_some_and(|(k, at)| *k == key && at.elapsed() < RECHECK)
            {
                continue;
            }
            let Some((channel_id, livestream_id)) = lookup(&key.slug).await else {
                match current.as_mut() {
                    Some(c) => c.checked = Instant::now(),
                    None => failed = Some((key, Instant::now())),
                }
                continue;
            };
            if same && livestream_id.is_none() {
                // Still offline: keep the socket as it is.
                if let Some(c) = current.as_mut() {
                    c.checked = Instant::now();
                }
                continue;
            }
            match open(&key.slug, channel_id, livestream_id).await {
                Some(client) => {
                    failed = None;
                    if let Some(old) = current.take() {
                        old.client.disconnect();
                    }
                    current = Some(Connected {
                        key,
                        client,
                        livestream_id,
                        checked: Instant::now(),
                    });
                }
                None => failed = Some((key, Instant::now())),
            }
        }
    })
    .detach();
}

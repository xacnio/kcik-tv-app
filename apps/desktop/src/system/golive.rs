//! Go-live notifications (opt-in, Windows only): Kick's realtime `private-userfeed.{id}` reports followed channels
//! going live, and those with the bell on get a toast that opens the stream. Nothing is polled.

use crate::system::i18n::tf;
use crate::{system::rt, account::session};
use gpui::App;
use kciktv_core::chat::userfeed::{self, StreamStarted};
use kciktv_core::chat::{ChatClient, ChatListener, Publication};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, LazyLock, Mutex, RwLock};
use std::time::{Duration, Instant};

/// How often the loop checks the feed's notices and the account.
const TICK: Duration = Duration::from_secs(1);
/// A channel that drops and comes back within this time is not announced again.
const QUIET_FOR: Duration = Duration::from_secs(30 * 60);
/// How long a channel's bell state is trusted before it's refetched.
const BELL_FOR: Duration = Duration::from_secs(15 * 60);

/// The channels' bells as last seen (lowercase slug → on, when).
static BELLS: LazyLock<Mutex<HashMap<String, (bool, Instant)>>> = LazyLock::new(Default::default);

/// The viewer toggled `slug`'s bell here, or a channel page saw it: the next go-live uses it.
pub fn remember_bell(slug: &str, on: bool) {
    BELLS
        .lock()
        .unwrap()
        .insert(slug.to_lowercase(), (on, Instant::now()));
}

/// Whether `slug`'s bell is on (only those are announced, as on kick.com). Refetched at most every [`BELL_FOR`];
/// on failure the last answer stands, and with none the channel is announced.
async fn bell_on(slug: &str) -> bool {
    let key = slug.to_lowercase();
    let cached = BELLS.lock().unwrap().get(&key).copied();
    if let Some((on, _)) = cached.filter(|(_, at)| at.elapsed() < BELL_FOR) {
        log::info!(
            "go-live: {key}'s bell is {} (seen lately)",
            if on { "on" } else { "off" }
        );
        return on;
    }
    let asked = key.clone();
    match rt::spawn(async move { rt::api().channel_me(&asked).await }).await {
        Some(Ok(me)) => {
            let on = me.has_notifications;
            log::info!("go-live: {key}'s bell is {}", if on { "on" } else { "off" });
            remember_bell(&key, on);
            on
        }
        Some(Err(e)) => {
            log::warn!("go-live: the bell of {key} could not be asked: {e}");
            cached.is_none_or(|(on, _)| on)
        }
        None => cached.is_none_or(|(on, _)| on),
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    go_live: bool,
}

static SAVED: LazyLock<RwLock<Saved>> = LazyLock::new(|| {
    RwLock::new(
        path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default(),
    )
});

fn path() -> Option<std::path::PathBuf> {
    Some(crate::system::secret::config_dir()?.join("notifications.json"))
}

pub fn go_live_enabled() -> bool {
    SAVED.read().unwrap().go_live
}

#[allow(dead_code)] // For the settings page.
pub fn set_go_live_enabled(on: bool) {
    SAVED.write().unwrap().go_live = on;
    let Some(p) = path() else { return };
    if let Ok(json) = serde_json::to_vec_pretty(&*SAVED.read().unwrap()) {
        if let Err(e) = crate::system::secret::write_private(&p, &json) {
            log::warn!("saving the notification choice failed: {e}");
        }
    }
}

/// Kick's go-live notices for the signed-in user, from its realtime feed.
struct Feed {
    /// Kept: dropping it closes the connection.
    _client: ChatClient,
    /// The account it was opened for.
    epoch: u64,
}

struct FeedListener(Mutex<Sender<StreamStarted>>);

impl ChatListener for FeedListener {
    fn auth_token(&self) -> Option<String> {
        session::raw_token()
    }
    fn user_id(&self) -> i64 {
        session::user().map(|u| u.id).unwrap_or(0)
    }
    fn on_connected(&self) {}
    fn on_disconnected(&self, reason: String) {
        log::debug!("go-live feed disconnected: {reason}");
    }
    fn on_reconnecting(&self, _attempt: u32, _max: u32) {}
    fn on_max_retries_reached(&self) {
        log::warn!("go-live feed gave up reconnecting; the periodic check goes on");
    }
    fn on_subscribed(&self, channel: String) {
        log::info!("go-live feed: subscribed to {channel}");
    }
    fn on_event(&self, publication: Publication) {
        log::info!(
            "go-live feed: {}",
            publication.event.as_deref().unwrap_or("?")
        );
        if publication.event.as_deref() != Some(userfeed::STREAM_STARTED) {
            return;
        }
        if let Some(started) = publication
            .data
            .as_deref()
            .and_then(userfeed::parse_stream_started)
        {
            let _ = self.0.lock().unwrap().send(started);
        }
    }
}

/// Starts watching once; idle while off or signed out.
pub fn start(cx: &mut App) {
    cx.spawn(async move |cx| {
        let mut announced: HashMap<String, Instant> = HashMap::new();
        let mut epoch = None;
        let mut feed: Option<Feed> = None;
        let (tx, rx) = channel::<StreamStarted>();
        let tx = Arc::new(Mutex::new(tx));
        loop {
            cx.background_executor().timer(TICK).await;
            if cx.update(|_| ()).is_err() {
                return;
            }
            let user_id = session::user().map(|u| u.id).filter(|id| *id > 0);
            if !go_live_enabled() || !session::signed_in() {
                feed = None;
                while rx.try_recv().is_ok() {}
                continue;
            }
            if epoch != Some(session::epoch()) {
                epoch = Some(session::epoch());
                feed = None;
            }
            // The feed for this account (its id arrives a moment after the token).
            if feed.as_ref().is_none_or(|f| f.epoch != session::epoch()) {
                if let Some(id) = user_id {
                    let client = ChatClient::new(
                        rt::handle(),
                        rt::http(),
                        Arc::new(FeedListener(Mutex::new(tx.lock().unwrap().clone()))),
                    );
                    client.subscribe_to_userfeed(id);
                    client.connect();
                    feed = Some(Feed {
                        _client: client,
                        epoch: session::epoch(),
                    });
                }
            }
            announced.retain(|_, at| at.elapsed() < QUIET_FOR);
            while let Ok(started) = rx.try_recv() {
                log::info!("go-live feed: {} went live", started.slug);
                if announced.contains_key(&started.slug) {
                    continue;
                }
                announced.insert(started.slug.clone(), Instant::now());
                notify_started(started).await;
            }
        }
    })
    .detach();
}

/// Fetches the channel's avatar and category, which the notice rarely has.
async fn notify_started(started: StreamStarted) {
    if !bell_on(&started.slug).await {
        log::info!("go-live: {} is live, its bell is off", started.slug);
        return;
    }
    let slug = started.slug.clone();
    let detail = rt::spawn(async move { rt::api().channel(&slug).await })
        .await
        .and_then(Result::ok);
    let avatar_url = started
        .profile_picture
        .clone()
        .or_else(|| detail.as_ref().map(|d| d.effective_profile_pic_url()))
        .filter(|u| !u.is_empty());
    let live = detail.as_ref().and_then(|d| d.livestream.clone());
    let title = Some(started.title.clone())
        .filter(|t| !t.is_empty())
        .or_else(|| live.as_ref().and_then(|l| l.session_title.clone()))
        .unwrap_or_default();
    let category = live
        .as_ref()
        .and_then(|l| l.categories.first())
        .map(|c| c.name.clone())
        .unwrap_or_default();
    let name = detail
        .as_ref()
        .map(|d| d.username().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or(started.username);
    show(&started.slug, &name, &title, &category, avatar_url).await;
}

/// Fetches the avatar (as a PNG file the notification can show) and posts the notification.
async fn show(slug: &str, name: &str, title: &str, category: &str, avatar_url: Option<String>) {
    let avatar = match avatar_url.filter(|u| !u.is_empty()) {
        Some(url) => {
            let slug = slug.to_string();
            rt::spawn(async move { avatar_file(&url, &slug).await })
                .await
                .flatten()
        }
        None => None,
    };
    log::info!("go-live: announcing {slug}");
    let heading = tf("golive_toast_title", &[&name]).to_string();
    toast::show(slug, &heading, title, category, avatar);
}

/// The avatar saved as `<cache>/KCIKTV/avatars/<slug>.png` (notifications show local files only).
async fn avatar_file(url: &str, slug: &str) -> Option<std::path::PathBuf> {
    // The slug comes from the live feed and becomes a file name: no `..`, separators or drive letters.
    if !crate::system::launch::is_slug(slug) {
        return None;
    }
    let request = kciktv_core::http::Request::get(url.to_string())
        .header("Accept", "image/*,*/*")
        .max_body(8 * 1024 * 1024);
    let reply = rt::http()
        .send_bytes(request)
        .await
        .ok()
        .filter(|r| r.is_success())?;
    let image = image::load_from_memory(&reply.bytes)
        .ok()?
        .thumbnail(128, 128);
    let dir = dirs::cache_dir()?.join(crate::system::secret::app_dir_name()).join("avatars");
    std::fs::create_dir_all(&dir).ok()?;
    let file = dir.join(format!("{slug}.png"));
    image
        .save_with_format(&file, image::ImageFormat::Png)
        .ok()?;
    Some(file)
}

#[cfg(windows)]
mod toast {
    use crate::system::launch::{self, Launch};
    use crate::root::Route;
    use std::sync::Mutex;
    use windows::UI::Notifications::ToastNotification;

    /// The same app id the chat's mention notifications use.
    const APP_ID: &str = "KCIKTV.Desktop";

    /// Posted notifications, kept so a click on one still reaches us.
    static POSTED: Mutex<Vec<ToastNotification>> = Mutex::new(Vec::new());

    fn escape(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
            .replace('\'', "&apos;")
    }

    /// Lets an unpackaged exe post notifications under [`APP_ID`], named and with the app's icon.
    fn register_app_id() {
        use std::sync::Once;
        use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW};
        use windows::core::HSTRING;
        static ONCE: Once = Once::new();
        ONCE.call_once(|| {
            let key = HSTRING::from(format!("Software\\Classes\\AppUserModelId\\{APP_ID}"));
            let set = |name: &str, value: &str| {
                let data: Vec<u16> = value.encode_utf16().chain(Some(0)).collect();
                // SAFETY: the data and its size in bytes are passed together.
                let result = unsafe {
                    RegSetKeyValueW(
                        HKEY_CURRENT_USER,
                        &key,
                        &HSTRING::from(name),
                        REG_SZ.0,
                        Some(data.as_ptr() as *const _),
                        (data.len() * 2) as u32,
                    )
                };
                if result.is_err() {
                    log::warn!("registering the notification app id ({name}): {result:?}");
                }
            };
            set("DisplayName", "KCIKTV");
            if let Some(icon) = app_icon_file() {
                set("IconUri", &icon.display().to_string());
            }
        });
    }

    /// The app icon as a file, for the notification header.
    fn app_icon_file() -> Option<std::path::PathBuf> {
        static ICON: &[u8] = include_bytes!("../../resources/app-icon.png");
        let dir = dirs::cache_dir()?.join(crate::system::secret::app_dir_name());
        std::fs::create_dir_all(&dir).ok()?;
        let file = dir.join("app-icon.png");
        if std::fs::metadata(&file).map(|m| m.len() as usize).ok() != Some(ICON.len()) {
            std::fs::write(&file, ICON).ok()?;
        }
        Some(file)
    }

    pub fn show(
        slug: &str,
        title: &str,
        body: &str,
        category: &str,
        avatar: Option<std::path::PathBuf>,
    ) {
        let link = format!("kciktv://{slug}");
        // Registered links start the app even after it quit; otherwise the click reaches the running app.
        let activation = if crate::system::protocol::is_registered() {
            format!(" activationType=\"protocol\" launch=\"{}\"", escape(&link))
        } else if crate::system::protocol::notify_registered() {
            let link = format!("{}://{slug}", crate::system::protocol::NOTIFY_SCHEME);
            format!(" activationType=\"protocol\" launch=\"{}\"", escape(&link))
        } else {
            format!(" launch=\"{}\"", escape(&link))
        };
        let image = avatar
            .map(|p| {
                format!(
                    "<image placement=\"appLogoOverride\" hint-crop=\"circle\" src=\"{}\"/>",
                    escape(&p.display().to_string())
                )
            })
            .unwrap_or_default();
        let attribution = if category.is_empty() {
            String::new()
        } else {
            format!(
                "<text placement=\"attribution\">{}</text>",
                escape(category)
            )
        };
        let xml = format!(
            "<toast{activation}><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text>{attribution}{image}</binding></visual></toast>",
            escape(title),
            escape(body),
        );
        let slug = slug.to_string();
        std::thread::spawn(move || {
            use windows::Data::Xml::Dom::XmlDocument;
            use windows::Foundation::TypedEventHandler;
            use windows::UI::Notifications::ToastNotificationManager;
            use windows::core::HSTRING;
            register_app_id();
            let shown = (|| -> windows::core::Result<()> {
                let doc = XmlDocument::new()?;
                doc.LoadXml(&HSTRING::from(xml))?;
                let toast = ToastNotification::CreateToastNotification(&doc)?;
                toast.Activated(&TypedEventHandler::new(move |_, _| {
                    launch::push(Launch::Route(Route::Watch { slug: slug.clone() }));
                    Ok(())
                }))?;
                ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))?
                    .Show(&toast)?;
                let mut posted = POSTED.lock().unwrap_or_else(|e| e.into_inner());
                posted.push(toast);
                if posted.len() > 16 {
                    posted.remove(0);
                }
                Ok(())
            })();
            if let Err(e) = shown {
                log::warn!("go-live notification: {e}");
            }
        });
    }
}

#[cfg(not(windows))]
mod toast {
    pub fn show(
        _slug: &str,
        _title: &str,
        _body: &str,
        _category: &str,
        _avatar: Option<std::path::PathBuf>,
    ) {
    }
}

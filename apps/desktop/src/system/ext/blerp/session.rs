//! The Blerp session: the viewer signs in on Blerp's own page ([`open_soundboard`]); its `blerp.com` cookies are
//! kept sealed in `<config dir>/KCIKTV/blerp.json`, restored when the page reopens and sent with Blerp API calls.

use crate::system::webview::{BlerpEvent, SavedCookie};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex, RwLock};

/// What `blerp.json` holds.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Stored {
    enabled: bool,
    /// The session's cookies (JSON), sealed by the vault.
    session_sealed: Option<String>,
}

#[derive(Default)]
struct State {
    loaded: bool,
    stored: Stored,
    /// The session once opened (the vault must be open).
    session: Option<Vec<SavedCookie>>,
}

static STATE: LazyLock<RwLock<State>> = LazyLock::new(Default::default);
/// Bumped when the session changes (a sign-in in the window, a sign-out).
static SESSION_GENERATION: AtomicU64 = AtomicU64::new(0);
/// The newest points report from the soundboard window: `(sequence, points, manual reward waiting)`.
static POINTS: Mutex<Option<(u64, i64, Option<bool>)>> = Mutex::new(None);
static POINTS_SEQ: AtomicU64 = AtomicU64::new(0);

use crate::account::vault::purpose::BLERP_SESSION as PURPOSE;

fn path() -> Option<std::path::PathBuf> {
    Some(crate::system::secret::config_dir()?.join("blerp.json"))
}

fn with_state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    let mut state = STATE.write().unwrap();
    if !state.loaded {
        state.loaded = true;
        if let Some(text) = path().and_then(|p| std::fs::read_to_string(p).ok()) {
            match serde_json::from_str::<Stored>(&text) {
                Ok(stored) => state.stored = stored,
                Err(e) => log::warn!("blerp.json unreadable: {e}"),
            }
        }
    }
    f(&mut state)
}

fn save(stored: &Stored) {
    let Some(path) = path() else { return };
    match serde_json::to_vec_pretty(stored) {
        Ok(bytes) => {
            if let Err(e) = crate::system::secret::write_private(&path, &bytes) {
                log::warn!("saving blerp.json failed: {e}");
            }
        }
        Err(e) => log::warn!("blerp.json not encodable: {e}"),
    }
}

/// Blerp's pre-extensions switch (migrated to the extension's own).
pub fn legacy_enabled() -> bool {
    with_state(|s| s.stored.enabled)
}

/// The session's cookies, opened from the vault on first use (`None` while locked).
fn session_cookies() -> Option<Vec<SavedCookie>> {
    with_state(|s| {
        if s.session.is_none() {
            let sealed = s.stored.session_sealed.clone()?;
            if !crate::account::vault::is_open() {
                return None;
            }
            let json = crate::account::vault::open_str(PURPOSE, &sealed)?;
            s.session = serde_json::from_str::<Vec<SavedCookie>>(&json).ok();
        }
        s.session.clone().filter(|c| !c.is_empty())
    })
}

/// The cookies as a `Cookie` header.
fn header(cookies: &[SavedCookie]) -> String {
    cookies
        .iter()
        .map(|c| format!("{}={}", c.name, c.value))
        .collect::<Vec<_>>()
        .join("; ")
}

/// The session as the `Cookie` header Blerp's API takes, if the viewer signed in to Blerp.
pub fn session() -> Option<String> {
    session_cookies()
        .map(|c| header(&c))
        .filter(|h| !h.is_empty())
}

pub fn has_session() -> bool {
    with_state(|s| {
        s.session
            .as_ref()
            .map_or(s.stored.session_sealed.is_some(), |c| !c.is_empty())
    })
}

/// Changes whenever the Blerp session does.
pub fn session_generation() -> u64 {
    SESSION_GENERATION.load(Ordering::Relaxed)
}

/// Keeps the session the soundboard window left (sealed; empty: signed out there).
fn store_session(cookies: Vec<SavedCookie>) {
    let sealed = if cookies.is_empty() {
        None
    } else {
        match serde_json::to_string(&cookies)
            .ok()
            .and_then(|json| crate::account::vault::seal_str(PURPOSE, &json))
        {
            Some(sealed) => Some(sealed),
            None => {
                // Kept for this run only.
                log::warn!(
                    "the Blerp sign-in could not be encrypted (the vault is locked); it will not be kept"
                );
                with_state(|s| s.session = Some(cookies));
                SESSION_GENERATION.fetch_add(1, Ordering::Relaxed);
                return;
            }
        }
    };
    let stored = with_state(|s| {
        s.session = Some(cookies);
        s.stored.session_sealed = sealed;
        s.stored.clone()
    });
    save(&stored);
    SESSION_GENERATION.fetch_add(1, Ordering::Relaxed);
}

/// Signs out of Blerp in the app (Settings › Extensions, a vault reset): the session, window and profile go.
pub fn forget_session() {
    let stored = with_state(|s| {
        s.session = Some(Vec::new());
        s.stored.session_sealed = None;
        s.stored.clone()
    });
    save(&stored);
    *POINTS.lock().unwrap() = None;
    crate::system::webview::clear_blerp();
    SESSION_GENERATION.fetch_add(1, Ordering::Relaxed);
    log::info!("Blerp sign-in forgotten");
}

/// The newest points report from the soundboard window: `(sequence, points, manual reward waiting)`.
pub fn points_report() -> Option<(u64, i64, Option<bool>)> {
    *POINTS.lock().unwrap()
}

/// Blerp's own sign-in page (with a Kick account); it returns to a page that tells the window it's done.
pub const SIGN_IN_URL: &str =
    "https://blerp.com/login?returnTo=/soundboard-browser-extension-return";

/// Opens Blerp's sign-in in the soundboard window (over `near`); it carries Kick's session so "Log in with Kick"
/// needs no form. Returns to `soundboard` (`blerp.com/x/…`) when given, else Blerp's extension return page.
pub fn sign_in(soundboard: Option<&str>, near: Option<isize>) {
    let url = login_url(soundboard);
    if let Err(e) = open_soundboard(&url, near, None) {
        log::warn!("opening Blerp's sign-in failed: {e}");
    }
}

/// Blerp's sign-in page, returning to the channel's soundboard (its `/x/…` path) when there is one.
fn login_url(soundboard: Option<&str>) -> String {
    let path = soundboard
        .and_then(|u| u.find("/x/").map(|at| &u[at..]))
        .map(|p| p.split(['?', '#']).next().unwrap_or(p))
        .filter(|p| p.len() > 3);
    match path {
        Some(path) => format!("https://blerp.com/login?returnTo={path}"),
        None => SIGN_IN_URL.to_string(),
    }
}

/// The soundboard window can open here (Windows: WebView2).
pub fn can_open() -> bool {
    crate::system::webview::can_open_site()
}

/// When the soundboard last went away (a click outside it, the button's own click among them).
static LAST_CLOSED: Mutex<Option<std::time::Instant>> = Mutex::new(None);

/// It went away a moment ago: the button click that dismissed it shouldn't reopen it (it toggles, like a menu).
pub fn just_closed() -> bool {
    LAST_CLOSED
        .lock()
        .unwrap()
        .is_some_and(|at| at.elapsed() < std::time::Duration::from_millis(350))
}

/// Opens the channel's soundboard as a menu at `anchor` (screen, physical px), or as a window over `near`.
pub fn open_soundboard(
    url: &str,
    near: Option<isize>,
    anchor: Option<[i32; 4]>,
) -> Result<(), String> {
    crate::system::webview::open_blerp(crate::system::webview::BlerpOpen {
        title: "Blerp · KCIKTV".into(),
        url: url.to_string(),
        near,
        anchor,
        session: session_cookies().unwrap_or_default(),
        kick_token: crate::account::session::raw_token(),
        events: Box::new(|event| match event {
            BlerpEvent::Session(cookies) => store_session(cookies),
            BlerpEvent::Points { points, manual } => {
                let seq = POINTS_SEQ.fetch_add(1, Ordering::Relaxed) + 1;
                *POINTS.lock().unwrap() = Some((seq, points, manual));
            }
            // A sign-in made there is already kept; the page asks the channel again.
            BlerpEvent::Closed => {
                *LAST_CLOSED.lock().unwrap() = Some(std::time::Instant::now());
                SESSION_GENERATION.fetch_add(1, Ordering::Relaxed);
            }
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_returns_to_the_soundboard() {
        assert_eq!(
            login_url(Some("https://blerp.com/x/jahrein?x=1")),
            "https://blerp.com/login?returnTo=/x/jahrein"
        );
        assert_eq!(login_url(None), SIGN_IN_URL);
        assert_eq!(login_url(Some("https://blerp.com/")), SIGN_IN_URL);
    }

    #[test]
    fn cookie_header() {
        let c = |name: &str, value: &str| SavedCookie {
            name: name.into(),
            value: value.into(),
            domain: ".blerp.com".into(),
            path: "/".into(),
            http_only: true,
            secure: true,
        };
        assert_eq!(
            header(&[c("a", "1"), c("jwt", "eyJ.x.y")]),
            "a=1; jwt=eyJ.x.y"
        );
        assert_eq!(header(&[]), "");
    }

    #[test]
    fn session_seals() {
        crate::account::vault::open_for_tests();
        let cookies = vec![SavedCookie {
            name: "t".into(),
            value: "eyJ.a.b".into(),
            domain: ".blerp.com".into(),
            path: "/".into(),
            http_only: false,
            secure: true,
        }];
        let sealed =
            crate::account::vault::seal_str(PURPOSE, &serde_json::to_string(&cookies).unwrap()).unwrap();
        assert!(!sealed.contains("eyJ"));
        let opened: Vec<SavedCookie> =
            serde_json::from_str(&crate::account::vault::open_str(PURPOSE, &sealed).unwrap()).unwrap();
        assert_eq!(opened, cookies);
        // Sealed for another purpose: not opened as a Blerp session.
        assert!(crate::account::vault::open_str(crate::account::vault::purpose::SESSION, &sealed).is_none());
    }
}

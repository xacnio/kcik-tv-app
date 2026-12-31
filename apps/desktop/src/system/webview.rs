//! A hidden WebView2 (via wry) on kick.com, so Kasada's own script signs requests made inside the page
//! ([`kasada_fetch`]), plus the app's browser windows. Webviews live on their own "kciktv-web" thread: their
//! nested message pumps would re-enter GPUI's window procedure mid-update. Windows only; elsewhere calls fail.

use std::sync::Mutex;
use std::time::Duration;

/// The bridge is dropped after this long unused (the next call loads it again).
pub const IDLE_TEARDOWN: Duration = Duration::from_secs(5 * 60);
/// ... and after this long while the app is out of sight (its Edge processes hold a lot of memory).
const AWAY_TEARDOWN: Duration = Duration::from_secs(60);

/// How long the bridge may sit unused before it goes.
fn idle_teardown() -> Duration {
    if crate::system::background::away() {
        AWAY_TEARDOWN
    } else {
        IDLE_TEARDOWN
    }
}
/// A request (including the first page load) fails after this long.
const FETCH_TIMEOUT: Duration = Duration::from_secs(45);
const KICK_HOME: &str = "https://kick.com/";
const KICK_LOGIN: &str = "https://kick.com/login";

#[derive(Debug, Clone, Default)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Reply {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }
    /// Kasada still challenged it (429 with `x-kpsdk-ct` / `x-kpsdk-r`).
    pub fn is_kasada_challenge(&self) -> bool {
        self.status == 429
            && (self.header("x-kpsdk-ct").is_some() || self.header("x-kpsdk-r").is_some())
    }
}

/// The bridge's state, for the sign-in page's hint line.
#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    /// Not running (never used, or torn down).
    Idle,
    /// Loading kick.com and waiting for Kasada.
    Loading,
    /// `kpsdk` is false when Kasada's script never showed up (requests may be refused).
    Ready {
        kpsdk: bool,
    },
    Failed(String),
}

/// How the browser sign-in window ended.
#[derive(Debug, Clone, PartialEq)]
pub enum BrowserOutcome {
    /// The `session_token` cookie, URL-decoded.
    Token(String),
    /// The user closed the window.
    Closed,
    Failed(String),
}

static STATUS: Mutex<Status> = Mutex::new(Status::Idle);

pub fn status() -> Status {
    STATUS.lock().unwrap().clone()
}

fn set_status(s: Status) {
    *STATUS.lock().unwrap() = s;
}

/// The bridge's browser profile: `%APPDATA%\KCIKTV\webview`.
fn data_dir() -> Option<std::path::PathBuf> {
    Some(crate::system::secret::config_dir()?.join("webview"))
}

/// Kick's sign-in cookies (`session_token`, `kick_session`) on kick.com or a subdomain (no domain: host-only).
#[cfg(any(windows, test))]
fn is_session_cookie(name: &str, domain: Option<&str>) -> bool {
    let kick = domain.is_none_or(|d| {
        let d = d.trim_start_matches('.').to_ascii_lowercase();
        d == "kick.com" || d.ends_with(".kick.com")
    });
    kick && matches!(name, "session_token" | "kick_session")
}

/// `%XX` escapes decoded (a cookie value as the browser keeps it).
pub fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Some(b) = std::str::from_utf8(&bytes[i + 1..i + 3])
                .ok()
                .and_then(|h| u8::from_str_radix(h, 16).ok())
            {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Makes `method url` from inside kick.com so Kasada's hook signs it. Headers the page may not set (Cookie,
/// Origin, Referer, User-Agent, `Sec-*`) are dropped; same-origin writes get `X-XSRF-TOKEN` from the cookie.
pub async fn kasada_fetch(
    method: &str,
    url: &str,
    headers: Vec<(String, String)>,
    body: Option<String>,
) -> Result<Reply, String> {
    #[cfg(windows)]
    {
        let (tx, rx) = tokio::sync::oneshot::channel();
        imp::send(imp::Cmd::Fetch(imp::FetchJob {
            method: method.to_uppercase(),
            url: url.to_string(),
            headers,
            body,
            done: tx,
            deadline: std::time::Instant::now() + FETCH_TIMEOUT,
        }))?;
        rx.await
            .map_err(|_| "the browser bridge stopped".to_string())?
    }
    #[cfg(not(windows))]
    {
        let _ = (method, url, headers, body);
        Err("the browser bridge needs Windows (WebView2)".into())
    }
}

/// Starts loading the bridge now, so the first request doesn't wait for kick.com.
pub fn warm_up() {
    #[cfg(windows)]
    if let Err(e) = imp::send(imp::Cmd::Warm) {
        log::warn!("browser bridge: {e}");
    }
}

/// Opens kick.com in its own window (centred over `near`) to sign in any way Kick offers; resolves with the
/// `session_token` cookie once it appears, or when the window is closed.
pub async fn browser_sign_in(title: String, near: Option<isize>) -> BrowserOutcome {
    #[cfg(windows)]
    {
        let (tx, rx) = tokio::sync::oneshot::channel();
        if let Err(e) = imp::send(imp::Cmd::OpenBrowser {
            title,
            near,
            done: tx,
        }) {
            return BrowserOutcome::Failed(e);
        }
        rx.await.unwrap_or(BrowserOutcome::Closed)
    }
    #[cfg(not(windows))]
    {
        let _ = (title, near);
        BrowserOutcome::Failed("the browser window needs Windows (WebView2)".into())
    }
}

/// Opens a kick.com `url` in an app browser window (centred over `near`), sharing the bridge's muted profile.
/// A sign-in made there is forgotten on close. One window at a time: an open one comes forward.
pub fn open_site(title: String, url: String, near: Option<isize>) -> Result<(), String> {
    open_site_with(SiteOpen {
        title,
        url,
        near,
        kick_token: None,
        click: None,
    })
}

/// How to open a kick.com page in the app's browser window ([`open_site_with`]).
pub struct SiteOpen {
    pub title: String,
    pub url: String,
    /// Centred over this window handle.
    pub near: Option<isize>,
    /// Kick's raw `session_token`, so the page sees the viewer signed in (forgotten when the window closes).
    pub kick_token: Option<String>,
    /// A CSS selector of a button to press once it shows (Kick's subscribe or gift: payment stays on Kick's page).
    pub click: Option<String>,
}

/// [`open_site`], signed in and pressing a button when asked; an already open window is reopened for it.
pub fn open_site_with(open: SiteOpen) -> Result<(), String> {
    #[cfg(windows)]
    {
        imp::send(imp::Cmd::OpenSite(open))
    }
    #[cfg(not(windows))]
    {
        let _ = open;
        Err("the browser window needs Windows (WebView2)".into())
    }
}

/// Presses the first visible `selector` once it appears (up to 30 s), once per page; with `signed_in`, only after
/// the session script's reload.
fn click_js(selector: &str, signed_in: bool) -> String {
    // A JSON string is a JS string literal.
    let selector = serde_json::to_string(selector).unwrap_or_else(|_| "\"\"".into());
    r#"(function(){try{if(window.top!==window)return;var h=location.hostname;if(!(h==="kick.com"||/\.kick\.com$/.test(h)))return;
if(__SIGNED__&&!document.cookie.split(";").some(function(c){return c.trim().indexOf("session_token=")===0}))return;
var k="kciktv-click:"+location.pathname;if(sessionStorage.getItem(k))return;
var sel=__SEL__,t0=Date.now();
var iv=setInterval(function(){var all=document.querySelectorAll(sel),b=null;
for(var i=0;i<all.length;i++){var r=all[i].getBoundingClientRect();if(r.width>0&&r.height>0&&!all[i].disabled){b=all[i];break}}
if(b){clearInterval(iv);sessionStorage.setItem(k,"1");b.scrollIntoView({block:"center"});setTimeout(function(){b.click()},350)}
else if(Date.now()-t0>30000){clearInterval(iv)}},250)}catch(e){}})();"#
        .replace("__SIGNED__", if signed_in { "true" } else { "false" })
        .replace("__SEL__", &selector)
}

/// Whether [`open_site`] can work here.
pub fn can_open_site() -> bool {
    cfg!(windows)
}

/// One cookie of the Blerp window, as the app keeps it (sealed by the vault).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct SavedCookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    #[serde(default)]
    pub http_only: bool,
    #[serde(default)]
    pub secure: bool,
}

/// What the Blerp window tells the app (on the browser thread: the receiver must be quick).
#[derive(Debug, Clone, PartialEq)]
pub enum BlerpEvent {
    /// Blerp's cookies changed (a sign-in on its page; empty: signed out).
    Session(Vec<SavedCookie>),
    /// Blerp's page read the viewer's points on the channel (and whether a manual reward waits).
    Points { points: i64, manual: Option<bool> },
    /// The window was closed.
    Closed,
}

/// How to open the Blerp window ([`open_blerp`]).
pub struct BlerpOpen {
    pub title: String,
    /// The channel's soundboard (`https://blerp.com/x/…`).
    pub url: String,
    /// Centred over this window handle.
    pub near: Option<isize>,
    /// The button's screen rect (physical px: left, top, right, bottom): opens there frameless, like a menu.
    pub anchor: Option<[i32; 4]>,
    /// The saved Blerp session, restored before the page loads.
    pub session: Vec<SavedCookie>,
    /// Kick's raw `session_token`, so the page sees the viewer signed in to Kick, as on Android.
    pub kick_token: Option<String>,
    pub events: Box<dyn Fn(BlerpEvent) + Send>,
}

/// Opens a channel's Blerp soundboard in an InPrivate window with sound (its own profile, nothing on disk); the
/// session goes in via [`BlerpOpen::session`] and out via [`BlerpEvent::Session`]. One window at a time.
pub fn open_blerp(open: BlerpOpen) -> Result<(), String> {
    #[cfg(windows)]
    {
        imp::send(imp::Cmd::OpenBlerp(open))
    }
    #[cfg(not(windows))]
    {
        let _ = open;
        Err("the browser window needs Windows (WebView2)".into())
    }
}

/// What a web extension's page asks of the app via `window.kciktv` (on the browser thread: receivers must be quick).
#[derive(Debug, Clone, PartialEq)]
pub enum ExtEvent {
    /// A short text on its button (`None`: cleared).
    Badge(Option<String>),
    /// A link to open (the app asks the viewer first).
    OpenUrl(String),
}

/// How to open a web extension's panel ([`open_ext`]).
pub struct ExtOpen {
    pub id: String,
    /// Its folder, served at `http://kext.localhost/`.
    pub dir: std::path::PathBuf,
    /// The page to open (a path in the folder).
    pub entry: String,
    /// Its own browser profile and storage.
    pub data_dir: Option<std::path::PathBuf>,
    /// The panel's size, in logical pixels.
    pub size: (u32, u32),
    /// The button's screen rect (physical px: left, top, right, bottom).
    pub anchor: Option<[i32; 4]>,
    pub near: Option<isize>,
    /// `kciktv.context` (JSON).
    pub context: String,
    pub events: Box<dyn Fn(ExtEvent) + Send>,
}

/// Opens a web extension's panel at its button like a menu (hidden on outside click, kept loaded a while). One
/// panel per extension: an open one takes the new context and comes forward.
pub fn open_ext(open: ExtOpen) -> Result<(), String> {
    #[cfg(windows)]
    {
        imp::send(imp::Cmd::OpenExt(open))
    }
    #[cfg(not(windows))]
    {
        let _ = open;
        Err("web extensions need Windows (WebView2)".into())
    }
}

/// `window.kciktv`, injected before the page's scripts run (`__CONTEXT__`: its context, JSON).
#[cfg(any(windows, test))]
const EXT_BRIDGE_JS: &str = r#"(() => {
  if (window.kciktv) return;
  let context = __CONTEXT__;
  let seq = 0;
  const waiting = new Map();
  const listeners = new Map();
  const call = (op, args) => new Promise((resolve, reject) => {
    const id = ++seq;
    waiting.set(id, { resolve, reject });
    window.ipc.postMessage(JSON.stringify(Object.assign({ id, op }, args || {})));
  });
  const emit = (name, data) => (listeners.get(name) || []).slice().forEach(cb => { try { cb(data); } catch (e) { console.error(e); } });
  Object.defineProperty(window, "kciktv", { value: Object.freeze({
    version: 1,
    get context() { return context; },
    on(name, cb) { if (!listeners.has(name)) listeners.set(name, []); listeners.get(name).push(cb); return () => this.off(name, cb); },
    off(name, cb) { const l = listeners.get(name) || []; const i = l.indexOf(cb); if (i >= 0) l.splice(i, 1); },
    storage: Object.freeze({
      get: (key) => call("storage.get", { key: String(key) }),
      set: (key, value) => call("storage.set", { key: String(key), value: value === undefined ? null : value }),
      remove: (key) => call("storage.remove", { key: String(key) }),
      keys: () => call("storage.keys"),
    }),
    setBadge: (text) => call("badge", { text: text == null ? null : String(text) }),
    openUrl: (url) => call("openUrl", { url: String(url) }),
    close: () => call("close"),
    __reply(id, ok, value) { const w = waiting.get(id); if (!w) return; waiting.delete(id); ok ? w.resolve(value) : w.reject(new Error(value)); },
    __context(next) { context = next; emit("context", next); },
    __shown() { emit("show", context); },
  }), configurable: false });
})();"#;

/// Closes the Blerp window if open, reporting its session first.
pub fn close_blerp() {
    #[cfg(windows)]
    if imp::running() {
        let _ = imp::send(imp::Cmd::CloseBlerp { report: true });
    }
}

/// Signs out of Blerp: the window closes without reporting, and its profile goes.
pub fn clear_blerp() {
    #[cfg(windows)]
    {
        if imp::running() {
            let _ = imp::send(imp::Cmd::CloseBlerp { report: false });
        }
        if let Some(dir) = blerp_data_dir().filter(|d| d.exists()) {
            // Still held by the browser processes for a moment after a close: best effort.
            std::thread::spawn(move || {
                for _ in 0..20 {
                    if std::fs::remove_dir_all(&dir).is_ok() || !dir.exists() {
                        return;
                    }
                    std::thread::sleep(Duration::from_secs(1));
                }
                log::debug!("the Blerp browser profile is still in use");
            });
        }
    }
}

/// The Blerp window's own profile (`%APPDATA%\KCIKTV\webview-blerp`): it plays sound, and one profile can't be
/// opened with two sets of switches.
#[cfg_attr(not(windows), allow(dead_code))]
fn blerp_data_dir() -> Option<std::path::PathBuf> {
    Some(crate::system::secret::config_dir()?.join("webview-blerp"))
}

/// Whether a cookie belongs to Blerp (`blerp.com` or a subdomain).
#[cfg(any(windows, test))]
fn is_blerp_domain(domain: &str) -> bool {
    let d = domain.trim_start_matches('.').to_ascii_lowercase();
    d == "blerp.com" || d.ends_with(".blerp.com")
}

/// Sign-in pages the Blerp window may show: Kick's own sign-in (linking the account) offers these.
#[cfg(any(windows, test))]
const BLERP_SIGN_IN_HOSTS: [&str; 3] = ["accounts.google.com", "appleid.apple.com", "id.twitch.tv"];

/// Where the Blerp window may go itself: Blerp, Kick and their sign-in pages, over https. It holds Kick's
/// session and has no address bar, so anything else opens in the browser (after the usual prompt).
#[cfg(any(windows, test))]
fn blerp_may_open(url: &str) -> bool {
    if url == "about:blank" {
        return true;
    }
    url::Url::parse(url).is_ok_and(|u| {
        u.scheme() == "https"
            && u.host_str().is_some_and(|h| {
                is_blerp_domain(h)
                    || h == "kick.com"
                    || h.ends_with(".kick.com")
                    || BLERP_SIGN_IN_HOSTS.contains(&h)
            })
    })
}

/// A Kick token as its cookie holds it (`123|abc` → `123%7Cabc`).
#[cfg(any(windows, test))]
fn cookie_escape(value: &str) -> String {
    value
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// Drops Kick's sign-in cookies from the hidden page before its next request, so the browser profile never keeps
/// a session (the app stores the token itself, encrypted).
pub fn forget_session() {
    #[cfg(windows)]
    if let Err(e) = imp::send(imp::Cmd::ForgetSession) {
        log::warn!("browser bridge: {e}");
    }
}

/// Closes the browser sign-in window, if open (its waiter gets `Closed`).
pub fn close_browser_sign_in() {
    #[cfg(windows)]
    if imp::running() {
        let _ = imp::send(imp::Cmd::CloseBrowser);
    }
}

/// Forgets everything the browser kept (cookies, Kasada's state, cache), on sign-out.
pub fn clear_data() {
    #[cfg(windows)]
    {
        if imp::running() {
            let _ = imp::send(imp::Cmd::Wipe);
        } else if let Some(dir) = data_dir() {
            if dir.exists() {
                if let Err(e) = std::fs::remove_dir_all(&dir) {
                    log::warn!("clearing the browser profile failed: {e}");
                }
            }
        }
    }
}

/// The page script: `window.__kc.fetch(id, request)` and the readiness report. `window.fetch` is looked up at
/// call time so the call goes through Kasada's hook, which the page installs later.
const BRIDGE_JS: &str = r#"(function () {
  if (window.top !== window || window.__kc || !/(^|\.)kick\.com$/.test(location.hostname)) return;
  var post = function (o) { try { window.ipc.postMessage(JSON.stringify(o)); } catch (e) {} };
  var skip = /^(cookie2?|origin|referer|user-agent|host|content-length|accept-encoding|accept-charset|connection|keep-alive|te|trailer|transfer-encoding|upgrade|via|date|dnt|expect|sec-.*|proxy-.*)$/i;
  var events = [];
  ['kpsdk-load', 'kpsdk-ready'].forEach(function (n) { document.addEventListener(n, function () { events.push(n); }); });
  window.__kc = {
    fetch: function (id, req) {
      try {
        var url = new URL(req.url, location.href);
        var same = url.origin === location.origin;
        var headers = new Headers();
        (req.headers || []).forEach(function (h) { if (!skip.test(h[0])) headers.set(h[0], h[1]); });
        if (same && req.method !== 'GET' && !headers.has('x-xsrf-token')) {
          var m = document.cookie.match(/(?:^|;\s*)XSRF-TOKEN=([^;]*)/);
          if (m) headers.set('X-XSRF-TOKEN', decodeURIComponent(m[1]));
        }
        var init = { method: req.method, headers: headers, credentials: same ? 'include' : 'same-origin', cache: 'no-store' };
        if (req.body != null && req.method !== 'GET' && req.method !== 'HEAD') init.body = req.body;
        window.fetch(url.toString(), init).then(function (r) {
          return r.text().then(function (t) {
            var hs = [];
            r.headers.forEach(function (v, k) { hs.push([k, v]); });
            post({ kind: 'reply', id: id, status: r.status, headers: hs, body: t });
          });
        }).catch(function (e) { post({ kind: 'reply', id: id, error: String(e) }); });
      } catch (e) { post({ kind: 'reply', id: id, error: String(e) }); }
    }
  };
  var t0 = Date.now();
  (function poll() {
    var ok = typeof window.KPSDK !== 'undefined' || typeof window._kpsdk !== 'undefined';
    var ms = Date.now() - t0;
    if ((ok && ms >= 300) || ms >= 15000) { post({ kind: 'ready', kpsdk: ok, ms: ms, events: events.join(',') }); return; }
    setTimeout(poll, 100);
  })();
})();"#;

/// The hidden page never plays anything (Kick's front page starts a stream).
const QUIET_JS: &str = r#"(function () {
  try {
    HTMLMediaElement.prototype.play = function () {
      try { this.muted = true; } catch (e) {}
      return Promise.reject(new DOMException('blocked', 'NotAllowedError'));
    };
  } catch (e) {}
})();"#;

/// In the sign-in window: opens Kick's sign-in dialog once the page has hydrated (as Android does).
const OPEN_LOGIN_JS: &str = r#"(function () {
  if (window.top !== window || !/(^|\.)kick\.com$/.test(location.hostname)) return;
  var start = Date.now();
  var t = setInterval(function () {
    if (document.querySelector('input[type="password"]') || Date.now() - start > 20000) { clearInterval(t); return; }
    if (document.readyState !== 'complete' || Date.now() - start < 1500) return;
    var b = document.querySelector('[data-testid="login"]');
    if (b) b.click();
  }, 800);
})();"#;

/// In the Blerp window: reads the viewer's points from Blerp's GraphQL answers (wrapping `fetch` and XHR) and
/// posts them to the app, like Android's `POINTS_INTERCEPTOR_SCRIPT`.
#[cfg_attr(not(windows), allow(dead_code))]
const BLERP_POINTS_JS: &str = r#"(function () {
  if (window.top !== window || window.__kcBlerp || !/(^|\.)blerp\.com$/.test(location.hostname)) return;
  window.__kcBlerp = true;
  var ENDPOINT = 'api.blerp.com/graphql';
  function findEdge(node, depth) {
    if (!node || typeof node !== 'object' || depth > 12) return null;
    if (Array.isArray(node)) {
      for (var i = 0; i < node.length; i++) { var f = findEdge(node[i], depth + 1); if (f !== null) return f; }
      return null;
    }
    if (typeof node.points === 'number' && (node.__typename === 'ChannelViewerEdge' || 'lastIncrementedAt' in node)) return node;
    for (var key in node) { var n = findEdge(node[key], depth + 1); if (n !== null) return n; }
    return null;
  }
  function report(text) {
    try {
      var edge = findEdge(JSON.parse(text), 0);
      if (!edge) return;
      var o = { kind: 'blerp-points', points: edge.points };
      if (typeof edge.showManualButton === 'boolean') o.manual = edge.showManualButton;
      window.ipc.postMessage(JSON.stringify(o));
    } catch (e) {}
  }
  var originalFetch = window.fetch;
  if (originalFetch) {
    window.fetch = function () {
      var args = arguments, target = args[0];
      var url = (typeof target === 'string') ? target : ((target && target.url) || '');
      return originalFetch.apply(this, args).then(function (response) {
        if (String(url).indexOf(ENDPOINT) === -1 || !response.body || response.status === 204 || response.status === 205) return response;
        return response.text().then(function (text) {
          report(text);
          var copy = new Response(text, { status: response.status, statusText: response.statusText, headers: response.headers });
          try { Object.defineProperty(copy, 'url', { value: response.url }); } catch (e) {}
          return copy;
        }, function () { return response; });
      });
    };
  }
  var open = XMLHttpRequest.prototype.open;
  XMLHttpRequest.prototype.open = function (method, url) { this.__kcUrl = url; return open.apply(this, arguments); };
  var send = XMLHttpRequest.prototype.send;
  XMLHttpRequest.prototype.send = function () {
    var xhr = this;
    xhr.addEventListener('load', function () {
      if (xhr.__kcUrl && String(xhr.__kcUrl).indexOf(ENDPOINT) !== -1) report(xhr.responseText);
    });
    return send.apply(this, arguments);
  };
})();"#;

/// A Blerp points report from the page's script: `(points, manual reward waiting)`.
#[cfg(any(windows, test))]
fn parse_blerp_ipc(body: &str) -> Option<(i64, Option<bool>)> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    if v.get("kind")?.as_str()? != "blerp-points" {
        return None;
    }
    let points = v.get("points")?.as_f64().filter(|p| p.is_finite())? as i64;
    Some((points, v.get("manual").and_then(|m| m.as_bool())))
}

#[cfg(windows)]
mod imp {
    use super::{
        BLERP_POINTS_JS, BRIDGE_JS, BlerpEvent, BlerpOpen, BrowserOutcome, EXT_BRIDGE_JS, ExtEvent,
        ExtOpen, KICK_HOME, KICK_LOGIN, OPEN_LOGIN_JS, QUIET_JS, Reply, SavedCookie, Status,
        set_status,
    };
    use std::cell::RefCell;
    use std::collections::{HashMap, VecDeque};
    use std::num::NonZeroIsize;
    use std::rc::Rc;
    use std::sync::Mutex;
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::time::{Duration, Instant};
    use tokio::sync::oneshot;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::{GetCurrentThreadId, INFINITE};
    use windows::Win32::UI::HiDpi::GetDpiForSystem;
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::{PCWSTR, w};
    use wry::{WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows};

    pub struct FetchJob {
        pub method: String,
        pub url: String,
        pub headers: Vec<(String, String)>,
        pub body: Option<String>,
        pub done: oneshot::Sender<Result<Reply, String>>,
        pub deadline: Instant,
    }

    pub enum Cmd {
        Fetch(FetchJob),
        Warm,
        OpenBrowser {
            title: String,
            near: Option<isize>,
            done: oneshot::Sender<BrowserOutcome>,
        },
        OpenSite(super::SiteOpen),
        CloseBrowser,
        ForgetSession,
        Wipe,
        OpenBlerp(BlerpOpen),
        OpenExt(ExtOpen),
        /// `report`: its session goes to the app first (else it's just dropped: a sign-out).
        CloseBlerp {
            report: bool,
        },
    }

    struct Handle {
        tx: Sender<Cmd>,
        thread: u32,
    }

    static HANDLE: Mutex<Option<Handle>> = Mutex::new(None);

    pub fn running() -> bool {
        HANDLE.lock().unwrap().is_some()
    }

    /// Hands `cmd` to the bridge thread, starting it the first time.
    pub fn send(cmd: Cmd) -> Result<(), String> {
        let mut handle = HANDLE.lock().unwrap();
        if handle.is_none() {
            let (tx, rx) = channel();
            let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel(1);
            std::thread::Builder::new()
                .name("kciktv-web".into())
                .spawn(move || {
                    // SAFETY: plain Win32 calls on this thread; the message queue exists before the id is handed
                    // out, so posted wake-ups are not lost.
                    let id = unsafe {
                        let mut msg = MSG::default();
                        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
                        GetCurrentThreadId()
                    };
                    let _ = ready_tx.send(id);
                    run(rx);
                })
                .map_err(|e| format!("the browser thread could not start: {e}"))?;
            let thread = ready_rx
                .recv()
                .map_err(|_| "the browser thread stopped".to_string())?;
            *handle = Some(Handle { tx, thread });
        }
        let h = handle.as_ref().unwrap();
        h.tx.send(cmd)
            .map_err(|_| "the browser thread stopped".to_string())?;
        // SAFETY: posting to a thread that has a message queue.
        unsafe {
            let _ = PostThreadMessageW(h.thread, WM_APP, WPARAM(0), LPARAM(0));
        }
        Ok(())
    }

    thread_local! {
        /// Windows whose close button was pressed (the sign-in or site window, the Blerp window).
        static CLOSE_ASKED: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) };
        /// Menu-like windows (the Blerp popup) that go away when another window comes forward.
        static POPUPS: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) };
        /// Popups that lost the foreground, to hide.
        static DISMISSED: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) };
    }

/// A hidden Blerp popup is dropped after this long (reopening is then slower).
    const BLERP_KEEP_HIDDEN: Duration = Duration::from_secs(10 * 60);

    /// How long a hidden popup or panel is kept: not at all once the app is out of sight.
    fn keep_hidden() -> Duration {
        if crate::system::background::away() {
            Duration::ZERO
        } else {
            BLERP_KEEP_HIDDEN
        }
    }

    const CLASS: PCWSTR = w!("KCIKTVWebHost");

    unsafe extern "system" fn wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_CLOSE {
            CLOSE_ASKED.with(|c| c.borrow_mut().push(hwnd.0 as isize));
            return LRESULT(0);
        }
        // A popup losing the foreground to another thread's window goes away, like a menu.
        if msg == WM_ACTIVATE
            && (wparam.0 & 0xffff) as u32 == WA_INACTIVE
            && POPUPS.with(|p| p.borrow().contains(&(hwnd.0 as isize)))
        {
            let other = HWND(lparam.0 as _);
            // SAFETY: reading a window's thread (any window, any thread).
            let ours = !other.is_invalid()
                && unsafe { GetWindowThreadProcessId(other, None) }
                    == unsafe { GetCurrentThreadId() };
            if !ours {
                DISMISSED.with(|d| d.borrow_mut().push(hwnd.0 as isize));
            }
        }
        // SAFETY: default handling of our own window's messages.
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    fn register_class() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            // SAFETY: a window class of this module with a 'static name and procedure.
            unsafe {
                let instance = GetModuleHandleW(None).unwrap_or_default();
                let class = WNDCLASSW {
                    lpfnWndProc: Some(wndproc),
                    hInstance: instance.into(),
                    lpszClassName: CLASS,
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    // The app icon (resource 1).
                    hIcon: LoadIconW(Some(instance.into()), PCWSTR(1 as _)).unwrap_or_default(),
                    hbrBackground: windows::Win32::Graphics::Gdi::HBRUSH(
                        windows::Win32::Graphics::Gdi::GetStockObject(
                            windows::Win32::Graphics::Gdi::BLACK_BRUSH,
                        )
                        .0,
                    ),
                    ..Default::default()
                };
                RegisterClassW(&class);
            }
        });
    }

    /// An HWND as wry wants it.
    struct Host(HWND);

    impl raw_window_handle::HasWindowHandle for Host {
        fn window_handle(
            &self,
        ) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
            let hwnd = NonZeroIsize::new(self.0.0 as isize)
                .ok_or(raw_window_handle::HandleError::Unavailable)?;
            let raw = raw_window_handle::RawWindowHandle::Win32(
                raw_window_handle::Win32WindowHandle::new(hwnd),
            );
            // SAFETY: the window outlives the webview built on it (dropped first, see `close`).
            Ok(unsafe { raw_window_handle::WindowHandle::borrow_raw(raw) })
        }
    }

    fn scale(v: i32) -> i32 {
        // SAFETY: no arguments.
        let dpi = unsafe { GetDpiForSystem() } as i32;
        v * dpi.max(96) / 96
    }

    /// The bridge's host: a tool window far off-screen, shown without activation (WebView2 throttles hidden pages).
    fn hidden_host() -> Result<HWND, String> {
        register_class();
        // SAFETY: creating and showing our own window on this thread.
        unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                CLASS,
                w!("KCIKTV bridge"),
                WS_POPUP,
                -32000,
                -32000,
                1024,
                768,
                None,
                None,
                Some(GetModuleHandleW(None).unwrap_or_default().into()),
                None,
            )
            .map_err(|e| e.to_string())?;
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            Ok(hwnd)
        }
    }

    /// The sign-in window (or a larger one to browse in), centred over `near` (else the screen).
    fn browser_host(title: &str, near: Option<isize>, large: bool) -> Result<HWND, String> {
        register_class();
        let (w, h) = if large {
            // SAFETY: no arguments.
            let (sw, sh) =
                unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
            (scale(1200).min(sw * 9 / 10), scale(820).min(sh * 9 / 10))
        } else {
            (scale(500), scale(780))
        };
        // SAFETY: reading another window's rectangle (any thread may), creating our own window.
        unsafe {
            let mut area = RECT {
                left: 0,
                top: 0,
                right: GetSystemMetrics(SM_CXSCREEN),
                bottom: GetSystemMetrics(SM_CYSCREEN),
            };
            if let Some(near) = near {
                let mut r = RECT::default();
                if GetWindowRect(HWND(near as _), &mut r).is_ok() && r.right > r.left {
                    area = r;
                }
            }
            let x = area.left + (area.right - area.left - w) / 2;
            let y = (area.top + (area.bottom - area.top - h) / 2).max(0);
            let title: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                CLASS,
                PCWSTR(title.as_ptr()),
                WS_OVERLAPPEDWINDOW,
                x,
                y,
                w,
                h,
                None,
                None,
                Some(GetModuleHandleW(None).unwrap_or_default().into()),
                None,
            )
            .map_err(|e| e.to_string())?;
            let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
            let _ = SetForegroundWindow(hwnd);
            Ok(hwnd)
        }
    }

    /// The Blerp popup's place for button `anchor`: under it, right-aligned, else over it; on the button's monitor.
    fn popup_rect(anchor: [i32; 4], size: (u32, u32)) -> (i32, i32, i32, i32) {
        use windows::Win32::Graphics::Gdi::{
            GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect,
        };
        let [left, top, right, bottom] = anchor;
        let gap = scale(8);
        // SAFETY: plain structures filled by the calls.
        let work = unsafe {
            let monitor = MonitorFromRect(
                &RECT {
                    left,
                    top,
                    right,
                    bottom,
                },
                MONITOR_DEFAULTTONEAREST,
            );
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(monitor, &mut info).as_bool() {
                info.rcWork
            } else {
                RECT {
                    left: 0,
                    top: 0,
                    right: GetSystemMetrics(SM_CXSCREEN),
                    bottom: GetSystemMetrics(SM_CYSCREEN),
                }
            }
        };
        let w = scale(size.0 as i32).min(work.right - work.left - 2 * gap);
        let below = work.bottom - bottom - 2 * gap;
        let above = top - work.top - 2 * gap;
        let want = scale(size.1 as i32);
        let (y, h) = if below >= want || below >= above {
            (bottom + gap, want.min(below))
        } else {
            let h = want.min(above);
            (top - gap - h, h)
        };
        let x = (right - w).clamp(work.left + gap, (work.right - gap - w).max(work.left + gap));
        (x, y, w, h.max(scale(240)))
    }

    /// The Blerp popup: no frame, rounded, out of the taskbar, at `anchor`.
    fn popup_host(anchor: [i32; 4], size: (u32, u32)) -> Result<HWND, String> {
        register_class();
        let (x, y, w, h) = popup_rect(anchor, size);
        // SAFETY: creating and styling our own window.
        unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                CLASS,
                w!("Blerp"),
                WS_POPUP | WS_CLIPCHILDREN,
                x,
                y,
                w,
                h,
                None,
                None,
                Some(GetModuleHandleW(None).unwrap_or_default().into()),
                None,
            )
            .map_err(|e| e.to_string())?;
            use windows::Win32::Graphics::Dwm::{
                DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
                DwmSetWindowAttribute,
            };
            let round = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                std::ptr::from_ref(&round).cast(),
                size_of_val(&round) as u32,
            );
            // A faint light rim (COLORREF 0x00BBGGRR), like the app's floating panes.
            let rim: u32 = 0x0034_3434;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                std::ptr::from_ref(&rim).cast(),
                size_of_val(&rim) as u32,
            );
            POPUPS.with(|p| p.borrow_mut().push(hwnd.0 as isize));
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
            Ok(hwnd)
        }
    }

    /// A zero-size anchor at the middle of window `near` (else of the screen).
    fn centre_of(near: Option<isize>) -> [i32; 4] {
        // SAFETY: reading a window's rectangle and the screen's size.
        unsafe {
            let mut r = RECT::default();
            if let Some(near) = near {
                if GetWindowRect(HWND(near as _), &mut r).is_ok() && r.right > r.left {
                    let (x, y) = ((r.left + r.right) / 2, (r.top + r.bottom) / 3);
                    return [x, y, x, y];
                }
            }
            let (x, y) = (
                GetSystemMetrics(SM_CXSCREEN) / 2,
                GetSystemMetrics(SM_CYSCREEN) / 4,
            );
            [x, y, x, y]
        }
    }

    fn hide_ext(e: &mut ExtWindow, now: Instant) {
        // SAFETY: our own window.
        unsafe {
            let _ = ShowWindow(e.host, SW_HIDE);
        }
        e.hidden_at = Some(now);
        let _ = e
            .view
            .evaluate_script("window.dispatchEvent(new Event('kciktv:hide'));");
    }

    /// A file of a web extension's folder for its page (404 outside it or missing).
    fn ext_file(
        dir: &std::path::Path,
        path: &str,
    ) -> wry::http::Response<std::borrow::Cow<'static, [u8]>> {
        let file = crate::system::ext::web::resolve(dir, path).and_then(|f| {
            let bytes = std::fs::read(&f).ok()?;
            Some((crate::system::ext::web::mime(&f), bytes))
        });
        let builder = wry::http::Response::builder()
            .header("Cache-Control", "no-store")
            .header("X-Content-Type-Options", "nosniff");
        match file {
            Some((mime, bytes)) => builder
                .status(200)
                .header("Content-Type", mime)
                .body(std::borrow::Cow::Owned(bytes)),
            None => builder
                .status(404)
                .header("Content-Type", "text/plain")
                .body(std::borrow::Cow::Borrowed(&b"not found"[..])),
        }
        .unwrap_or_else(|_| wry::http::Response::new(std::borrow::Cow::Borrowed(&b""[..])))
    }

    /// `kciktv.storage`: a JSON object in the extension's data folder.
    fn ext_storage(
        path: Option<&std::path::Path>,
        op: &str,
        msg: &serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        let path = path.ok_or("no storage")?;
        let mut data: serde_json::Map<String, serde_json::Value> = std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        let key = msg.get("key").and_then(|k| k.as_str()).unwrap_or_default();
        match op {
            "storage.get" => Ok(data.get(key).cloned().unwrap_or_default()),
            "storage.keys" => Ok(data.keys().cloned().collect::<Vec<_>>().into()),
            "storage.set" | "storage.remove" => {
                if key.is_empty() {
                    return Err("no key".into());
                }
                if op == "storage.set" {
                    data.insert(
                        key.to_string(),
                        msg.get("value").cloned().unwrap_or_default(),
                    );
                } else {
                    data.remove(key);
                }
                let text = serde_json::to_string(&data).map_err(|e| e.to_string())?;
                if text.len() > EXT_STORAGE_MAX {
                    return Err("storage is full (1 MB)".into());
                }
                if let Some(dir) = path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                std::fs::write(path, text).map_err(|e| e.to_string())?;
                Ok(serde_json::Value::Null)
            }
            _ => Err("unknown storage call".into()),
        }
    }

    fn destroy(hwnd: HWND) {
        POPUPS.with(|p| p.borrow_mut().retain(|h| *h != hwnd.0 as isize));
        // SAFETY: our own window, on its thread.
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }

    enum Event {
        Ready {
            kpsdk: bool,
            ms: u64,
            events: String,
        },
        Reply {
            id: u64,
            result: Result<Reply, String>,
        },
        PageStarted,
    }

    struct Hidden {
        host: HWND,
        view: WebView,
        ready: bool,
        started: Instant,
    }

    struct Browser {
        host: HWND,
        view: WebView,
        done: Option<oneshot::Sender<BrowserOutcome>>,
        next_poll: Instant,
        /// The token once taken; the window closes when the profile no longer has the cookie (deletion is
        /// async), or at this deadline.
        captured: Option<(String, Instant)>,
        /// Opened to use the site ([`super::open_site`]): no sign-in is awaited.
        browse: bool,
    }

    /// The Blerp window ([`super::open_blerp`]).
    struct BlerpWindow {
        host: HWND,
        view: WebView,
        events: Box<dyn Fn(BlerpEvent) + Send>,
        /// The session as last reported (sorted), to report only changes.
        session: Vec<SavedCookie>,
        next_poll: Instant,
        /// Opened as a menu at a button (no frame; hidden, not closed, when dismissed).
        popup: bool,
        /// Dismissed (hidden) since.
        hidden_at: Option<Instant>,
        /// Kick's raw sign-in token its pages were given.
        kick_token: Option<String>,
    }

    struct Bridge {
        context: WebContext,
        hidden: Option<Hidden>,
        browser: Option<Browser>,
        blerp: Option<BlerpWindow>,
        /// The Blerp window's profile (made on first use; see [`super::blerp_data_dir`]).
        blerp_context: Option<WebContext>,
        /// Points reports from the Blerp page's script.
        blerp_points: Rc<RefCell<VecDeque<(i64, Option<bool>)>>>,
        /// Web extensions' panels by id, with their profiles (kept while their webview lives).
        exts: HashMap<String, ExtWindow>,
        ext_contexts: HashMap<String, WebContext>,
        /// Calls from the panels' `window.kciktv` (extension id, message).
        ext_calls: Rc<RefCell<VecDeque<(String, String)>>>,
        events: Rc<RefCell<VecDeque<Event>>>,
        queued: Vec<FetchJob>,
        inflight: HashMap<u64, FetchJob>,
        next_id: u64,
        last_used: Instant,
        /// Removing the profile folder once the browser processes let go of it.
        wipe_until: Option<Instant>,
        /// Kick's session cookies go before the next request.
        forget_session: bool,
    }

    /// Chromium switches: wry's defaults plus no autoplay and muted. Kick webviews share one profile, so all use
    /// exactly these.
    const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --autoplay-policy=document-user-activation-required --mute-audio";
    /// The Blerp window's: its sounds are meant to be heard (previews). SmartScreen stays on there: it holds
    /// Kick's session and shows no address.
    const BLERP_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI";
    /// Web extension panels': wry's defaults (they show their own files).
    const EXT_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection";
    /// How often the Blerp window's cookies are read (so a sign-in is kept even if the app closes).
    const BLERP_POLL: Duration = Duration::from_secs(2);
    /// The Blerp popup's size (logical pixels).
    const BLERP_SIZE: (u32, u32) = (400, 640);
    /// A web extension's stored data limit (bytes of JSON).
    const EXT_STORAGE_MAX: usize = 1 << 20;

    /// A web extension's panel ([`super::open_ext`]).
    struct ExtWindow {
        host: HWND,
        view: WebView,
        events: Box<dyn Fn(ExtEvent) + Send>,
        storage: Option<std::path::PathBuf>,
        hidden_at: Option<Instant>,
    }

    fn run(rx: Receiver<Cmd>) {
        let dir = super::data_dir();
        let mut bridge = Bridge {
            context: WebContext::new(dir),
            hidden: None,
            browser: None,
            blerp: None,
            blerp_context: None,
            blerp_points: Rc::new(RefCell::new(VecDeque::new())),
            exts: HashMap::new(),
            ext_contexts: HashMap::new(),
            ext_calls: Rc::new(RefCell::new(VecDeque::new())),
            events: Rc::new(RefCell::new(VecDeque::new())),
            queued: Vec::new(),
            inflight: HashMap::new(),
            next_id: 1,
            last_used: Instant::now(),
            wipe_until: None,
            // A session a crash left in the profile goes before the first request.
            forget_session: true,
        };
        loop {
            // SAFETY: the usual message loop of this thread's windows.
            unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            while let Ok(cmd) = rx.try_recv() {
                bridge.handle(cmd);
            }
            bridge.tick();
            let wait = if bridge.busy() {
                100
            } else if bridge.hidden.is_some()
                || bridge.wipe_until.is_some()
                || bridge.blerp.is_some()
                || !bridge.exts.is_empty()
            {
                1000
            } else {
                INFINITE
            };
            // SAFETY: waits for input or a posted message on this thread.
            unsafe {
                MsgWaitForMultipleObjectsEx(None, wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
        }
    }

    impl Bridge {
        fn busy(&self) -> bool {
            !self.queued.is_empty()
                || !self.inflight.is_empty()
                || self.browser.is_some()
                || self.blerp.as_ref().is_some_and(|b| b.hidden_at.is_none())
                || self.exts.values().any(|e| e.hidden_at.is_none())
                || self.hidden.as_ref().is_some_and(|h| !h.ready)
        }

        fn handle(&mut self, cmd: Cmd) {
            match cmd {
                Cmd::Fetch(job) => {
                    self.last_used = Instant::now();
                    self.queued.push(job);
                    self.ensure_hidden();
                }
                Cmd::Warm => {
                    self.last_used = Instant::now();
                    self.ensure_hidden();
                }
                Cmd::OpenBrowser { title, near, done } => {
                    if self.browser.as_ref().is_some_and(|b| b.browse) {
                        self.close_browser(BrowserOutcome::Closed);
                    }
                    self.open_browser(&title, near, done)
                }
                Cmd::OpenSite(open) => self.open_site(open),
                Cmd::CloseBrowser => self.close_browser(BrowserOutcome::Closed),
                Cmd::ForgetSession => self.forget_session = true,
                Cmd::Wipe => self.wipe(),
                Cmd::OpenBlerp(open) => self.open_blerp(open),
                Cmd::CloseBlerp { report } => self.close_blerp(report),
                Cmd::OpenExt(open) => self.open_ext(open),
            }
        }

        fn builder<'a>(context: &'a mut WebContext) -> WebViewBuilder<'a> {
            WebViewBuilder::new_with_web_context(context)
                .with_additional_browser_args(BROWSER_ARGS)
                .with_default_context_menus(false)
                .with_devtools(cfg!(debug_assertions))
        }

        fn ensure_hidden(&mut self) {
            if self.hidden.is_some() {
                return;
            }
            set_status(Status::Loading);
            let host = match hidden_host() {
                Ok(h) => h,
                Err(e) => {
                    return self.fail_all(format!("the bridge window could not be created: {e}"));
                }
            };
            let events = self.events.clone();
            let page_events = self.events.clone();
            let built = Self::builder(&mut self.context)
                .with_url(KICK_HOME)
                .with_initialization_script_for_main_only(QUIET_JS, true)
                .with_initialization_script_for_main_only(BRIDGE_JS, true)
                .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
                .with_on_page_load_handler(move |event, url| {
                    if matches!(event, wry::PageLoadEvent::Started) {
                        log::debug!("bridge: loading {url}");
                        page_events.borrow_mut().push_back(Event::PageStarted);
                    }
                })
                .with_ipc_handler(move |req| {
                    if let Some(e) = parse_ipc(req.body()) {
                        events.borrow_mut().push_back(e);
                    }
                })
                .build(&Host(host));
            match built {
                Ok(view) => {
                    log::info!("bridge: loading kick.com");
                    self.hidden = Some(Hidden {
                        host,
                        view,
                        ready: false,
                        started: Instant::now(),
                    });
                }
                Err(e) => {
                    destroy(host);
                    log::warn!("bridge: WebView2 could not start: {e}");
                    self.fail_all(format!("WebView2 could not start: {e}"));
                }
            }
        }

        /// The kick.com cookies of the app's Kick profile (via its hidden page, started if needed); no sign-in among
        /// them, since the app keeps that itself.
        fn kick_profile_cookies(&mut self) -> Vec<wry::cookie::Cookie<'static>> {
            self.ensure_hidden();
            let Some(h) = self.hidden.as_ref() else {
                return Vec::new();
            };
            h.view
                .cookies()
                .or_else(|_| h.view.cookies_for_url(KICK_HOME))
                .unwrap_or_default()
                .into_iter()
                .filter(|c| {
                    c.domain().is_none_or(|d| {
                        let d = d.trim_start_matches('.').to_ascii_lowercase();
                        d == "kick.com" || d.ends_with(".kick.com")
                    }) && !super::is_session_cookie(c.name(), c.domain())
                })
                .collect()
        }

        fn fail_all(&mut self, error: String) {
            set_status(Status::Failed(error.clone()));
            for job in self
                .queued
                .drain(..)
                .chain(self.inflight.drain().map(|(_, j)| j))
            {
                let _ = job.done.send(Err(error.clone()));
            }
        }

        fn drop_hidden(&mut self) {
            if let Some(hidden) = self.hidden.take() {
                let host = hidden.host;
                drop(hidden.view);
                destroy(host);
            }
            for (_, job) in self.inflight.drain() {
                let _ = job.done.send(Err("the browser bridge was reset".into()));
            }
            set_status(Status::Idle);
        }

        fn tick(&mut self) {
            let now = Instant::now();
            let events: Vec<Event> = self.events.borrow_mut().drain(..).collect();
            for event in events {
                match event {
                    Event::Ready { kpsdk, ms, events } => {
                        if let Some(h) = self.hidden.as_mut() {
                            log::info!(
                                "bridge: ready after {} ms (page {ms} ms), Kasada {}{}",
                                h.started.elapsed().as_millis(),
                                if kpsdk { "loaded" } else { "NOT found" },
                                if events.is_empty() {
                                    String::new()
                                } else {
                                    format!(", events {events}")
                                }
                            );
                            h.ready = true;
                            set_status(Status::Ready { kpsdk });
                        }
                    }
                    Event::PageStarted => {
                        if let Some(h) = self.hidden.as_mut() {
                            if h.ready {
                                log::info!("bridge: the page navigated; waiting for Kasada again");
                            }
                            h.ready = false;
                        }
                    }
                    Event::Reply { id, result } => {
                        if let Some(job) = self.inflight.remove(&id) {
                            if let Ok(r) = &result {
                                log::debug!("bridge: {} {} -> {}", job.method, job.url, r.status);
                            }
                            let _ = job.done.send(result);
                        }
                    }
                }
            }

            let expired: Vec<u64> = self
                .inflight
                .iter()
                .filter(|(_, j)| j.deadline <= now)
                .map(|(id, _)| *id)
                .collect();
            for id in expired {
                if let Some(job) = self.inflight.remove(&id) {
                    let _ = job.done.send(Err("the request timed out".into()));
                }
            }
            let (late, waiting): (Vec<FetchJob>, Vec<FetchJob>) = std::mem::take(&mut self.queued)
                .into_iter()
                .partition(|j| j.deadline <= now);
            self.queued = waiting;
            for job in late {
                let _ = job.done.send(Err("kick.com did not load in time".into()));
            }

            // Queued requests go out once Kasada is there.
            if let Some(h) = self
                .hidden
                .as_ref()
                .filter(|h| h.ready && self.forget_session)
            {
                forget_session_cookies(&h.view);
                self.forget_session = false;
            }
            if self.hidden.as_ref().is_some_and(|h| h.ready) && !self.queued.is_empty() {
                for job in std::mem::take(&mut self.queued) {
                    let id = self.next_id;
                    self.next_id += 1;
                    let req = serde_json::json!({
                        "method": job.method,
                        "url": job.url,
                        "headers": job.headers.iter().map(|(n, v)| [n, v]).collect::<Vec<_>>(),
                        "body": job.body,
                    });
                    let script = format!("window.__kc && window.__kc.fetch({id}, {req});");
                    let sent = self
                        .hidden
                        .as_ref()
                        .map(|h| h.view.evaluate_script(&script));
                    match sent {
                        Some(Ok(())) => {
                            self.inflight.insert(id, job);
                        }
                        Some(Err(e)) => {
                            let _ = job
                                .done
                                .send(Err(format!("the page refused the request: {e}")));
                        }
                        None => {
                            let _ = job.done.send(Err("the browser bridge was reset".into()));
                        }
                    }
                }
                self.last_used = now;
            }

            // The sign-in window: closed by the user, or signed in.
            let closed = CLOSE_ASKED.with(|c| std::mem::take(&mut *c.borrow_mut()));
            if self
                .browser
                .as_ref()
                .is_some_and(|b| closed.contains(&(b.host.0 as isize)))
            {
                self.close_browser(BrowserOutcome::Closed);
            }
            if self
                .blerp
                .as_ref()
                .is_some_and(|b| closed.contains(&(b.host.0 as isize)))
            {
                self.close_blerp(true);
            }
            let dismissed = DISMISSED.with(|d| std::mem::take(&mut *d.borrow_mut()));
            self.ext_tick(&dismissed);
            if self
                .blerp
                .as_ref()
                .is_some_and(|b| b.hidden_at.is_none() && dismissed.contains(&(b.host.0 as isize)))
            {
                self.hide_blerp();
            }
            if self
                .blerp
                .as_ref()
                .and_then(|b| b.hidden_at)
                .is_some_and(|at| at.elapsed() >= keep_hidden())
            {
                self.close_blerp(false);
            }
            if self
                .blerp
                .as_ref()
                .is_some_and(|b| b.hidden_at.is_none() && b.next_poll <= now)
            {
                self.poll_blerp();
            }
            let points: Vec<(i64, Option<bool>)> =
                self.blerp_points.borrow_mut().drain(..).collect();
            if let Some(b) = self.blerp.as_ref() {
                for (points, manual) in points {
                    (b.events)(BlerpEvent::Points { points, manual });
                }
            }
            if self.browser.as_ref().is_some_and(|b| b.next_poll <= now) {
                self.poll_browser_cookie();
            }

            // Idle: give the memory back.
            if self.hidden.is_some()
                && self.queued.is_empty()
                && self.inflight.is_empty()
                && self.browser.is_none()
                && self.last_used.elapsed() >= super::idle_teardown()
            {
                log::info!("bridge: idle, closing it");
                self.drop_hidden();
            }

            // Sign-out: the profile goes once nothing holds it.
            if let Some(until) = self.wipe_until {
                if self.hidden.is_none() && self.browser.is_none() {
                    let gone = super::data_dir()
                        .is_none_or(|d| !d.exists() || std::fs::remove_dir_all(&d).is_ok());
                    if gone || now >= until {
                        if !gone {
                            log::warn!(
                                "bridge: the browser profile could not be removed (still in use)"
                            );
                        }
                        self.wipe_until = None;
                    }
                }
            }
        }

        fn wipe(&mut self) {
            log::info!("bridge: clearing the browser profile");
            for view in self
                .hidden
                .as_ref()
                .map(|h| &h.view)
                .into_iter()
                .chain(self.browser.as_ref().map(|b| &b.view))
            {
                if let Err(e) = view.clear_all_browsing_data() {
                    log::warn!("bridge: clearing the browsing data failed: {e}");
                }
            }
            // Kasada fingerprinted the old session: start over next time (Android's reset).
            if self.queued.is_empty() && self.inflight.is_empty() {
                self.drop_hidden();
            }
            self.wipe_until = Some(Instant::now() + Duration::from_secs(20));
        }

        fn open_browser(
            &mut self,
            title: &str,
            near: Option<isize>,
            done: oneshot::Sender<BrowserOutcome>,
        ) {
            if let Some(b) = self.browser.as_mut() {
                // Already open: bring it forward; the earlier waiter is told it was replaced.
                if let Some(old) = b.done.replace(done) {
                    let _ = old.send(BrowserOutcome::Closed);
                }
                // SAFETY: our own window.
                unsafe {
                    let _ = ShowWindow(b.host, SW_RESTORE);
                    let _ = SetForegroundWindow(b.host);
                }
                return;
            }
            let host = match browser_host(title, near, false) {
                Ok(h) => h,
                Err(e) => {
                    let _ = done.send(BrowserOutcome::Failed(e));
                    return;
                }
            };
            // Starts blank: an earlier sign-in's cookies go first, so it can't sign straight in.
            let built = Self::builder(&mut self.context)
                .with_url("about:blank")
                .with_initialization_script_for_main_only(OPEN_LOGIN_JS, true)
                .with_focused(true)
                .build(&Host(host));
            let view = match built {
                Ok(v) => v,
                Err(e) => {
                    destroy(host);
                    let _ = done.send(BrowserOutcome::Failed(format!(
                        "WebView2 could not start: {e}"
                    )));
                    return;
                }
            };
            forget_session_cookies(&view);
            if let Err(e) = view.load_url(KICK_LOGIN) {
                log::warn!("bridge: the sign-in window could not load kick.com: {e}");
            }
            log::info!("bridge: sign-in window open");
            self.browser = Some(Browser {
                host,
                view,
                done: Some(done),
                next_poll: Instant::now() + Duration::from_secs(1),
                captured: None,
                browse: false,
            });
        }

        fn open_site(&mut self, open: super::SiteOpen) {
            let super::SiteOpen {
                title,
                url,
                near,
                kick_token,
                click,
            } = open;
            let plain = kick_token.is_none() && click.is_none();
            if let Some(b) = self.browser.as_ref() {
                if b.browse && !plain {
                    // Its page scripts are set at creation, so it's rebuilt with these.
                    self.close_browser(BrowserOutcome::Closed);
                } else {
                    if b.browse {
                        let _ = b.view.load_url(&url);
                    }
                    // SAFETY: our own window.
                    unsafe {
                        let _ = ShowWindow(b.host, SW_RESTORE);
                        let _ = SetForegroundWindow(b.host);
                    }
                    return;
                }
            }
            let host = match browser_host(&title, near, true) {
                Ok(h) => h,
                Err(e) => {
                    log::warn!("bridge: the browser window could not be created: {e}");
                    return;
                }
            };
            let session = kick_session_js(kick_token.as_deref());
            let press = click
                .as_deref()
                .map(|selector| super::click_js(selector, kick_token.is_some()))
                .unwrap_or_default();
            let built = Self::builder(&mut self.context)
                .with_url(&url)
                .with_initialization_script_for_main_only(&session, true)
                .with_initialization_script_for_main_only(&press, true)
                .with_focused(true)
                .build(&Host(host));
            match built {
                Ok(view) => {
                    log::info!(
                        "bridge: browser window open (signed in: {}, presses a button: {})",
                        kick_token.is_some(),
                        click.is_some()
                    );
                    self.browser = Some(Browser {
                        host,
                        view,
                        done: None,
                        next_poll: Instant::now(),
                        captured: None,
                        browse: true,
                    });
                }
                Err(e) => {
                    destroy(host);
                    log::warn!("bridge: WebView2 could not start: {e}");
                }
            }
        }

        fn poll_browser_cookie(&mut self) {
            let Some(b) = self.browser.as_mut() else {
                return;
            };
            if b.browse {
                b.next_poll = Instant::now() + Duration::from_secs(3600);
                return;
            }
            b.next_poll = Instant::now() + Duration::from_millis(800);
            if let Some((token, deadline)) = b.captured.clone() {
                // Not kept in the profile: the app stores the token itself, sealed by the vault.
                let lingering = forget_session_cookies(&b.view);
                if lingering && Instant::now() < deadline {
                    b.next_poll = Instant::now() + Duration::from_millis(150);
                    return;
                }
                if lingering {
                    log::warn!(
                        "bridge: the session cookie could not be removed from the sign-in profile"
                    );
                }
                self.close_browser(BrowserOutcome::Token(token));
                return;
            }
            let cookies = match b.view.cookies_for_url(KICK_HOME) {
                Ok(c) => c,
                Err(e) => {
                    log::debug!("bridge: reading cookies failed: {e}");
                    return;
                }
            };
            let token = cookies
                .iter()
                .find(|c| c.name() == "session_token")
                .map(|c| super::percent_decode(c.value()).trim().to_string())
                .filter(|t| !t.is_empty());
            if let Some(token) = token {
                log::info!("bridge: the sign-in window has a session");
                forget_session_cookies(&b.view);
                b.captured = Some((token, Instant::now() + Duration::from_secs(3)));
                b.next_poll = Instant::now() + Duration::from_millis(150);
            }
        }

        fn open_blerp(&mut self, open: BlerpOpen) {
            // A window of the other kind (popup vs framed) is made anew.
            if self
                .blerp
                .as_ref()
                .is_some_and(|b| b.popup != open.anchor.is_some())
            {
                self.close_blerp(true);
            }
            // Kick's sign-in changed (signed in, out, or as someone else): its pages need the new one.
            let token = open
                .kick_token
                .as_deref()
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_string);
            if self.blerp.as_ref().is_some_and(|b| b.kick_token != token) {
                self.close_blerp(true);
            }
            if self.blerp.is_some() {
                // Kick's session again (it may have changed since the window opened).
                let kick = self.kick_profile_cookies();
                if let Some(b) = self.blerp.as_ref() {
                    give_kick_session(&b.view, &kick, open.kick_token.as_deref());
                }
            }
            if let Some(b) = self.blerp.as_mut() {
                b.events = open.events;
                b.hidden_at = None;
                if let Some(anchor) = open.anchor {
                    let (x, y, w, h) = popup_rect(anchor, BLERP_SIZE);
                    // SAFETY: our own window.
                    unsafe {
                        let _ =
                            SetWindowPos(b.host, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
                    }
                }
                if b.view.url().ok().as_deref() != Some(open.url.as_str()) {
                    let _ = b.view.load_url(&open.url);
                }
                // SAFETY: our own window.
                unsafe {
                    let _ = ShowWindow(b.host, SW_RESTORE);
                    let _ = SetForegroundWindow(b.host);
                }
                return;
            }
            let host = match open.anchor {
                Some(anchor) => popup_host(anchor, BLERP_SIZE),
                None => browser_host(&open.title, open.near, false),
            };
            let host = match host {
                Ok(h) => h,
                Err(e) => {
                    log::warn!("bridge: the Blerp window could not be created: {e}");
                    return;
                }
            };
            let points = self.blerp_points.clone();
            let context = self
                .blerp_context
                .get_or_insert_with(|| WebContext::new(super::blerp_data_dir()));
            let built = WebViewBuilder::new_with_web_context(context)
                .with_additional_browser_args(BLERP_ARGS)
                .with_incognito(true)
                .with_devtools(cfg!(debug_assertions))
                .with_url("about:blank")
                .with_initialization_script_for_main_only(BLERP_POINTS_JS, true)
                .with_initialization_script_for_main_only(BLERP_KICK_DIAG_JS, true)
                .with_initialization_script_for_main_only(kick_session_js(token.as_deref()), true)
                .with_navigation_handler(|url| {
                    // Log where the window goes without the query: it may carry codes.
                    let bare = url.split(['?', '#']).next().unwrap_or("");
                    if super::blerp_may_open(&url) {
                        log::info!("bridge: Blerp window -> {bare}");
                        return true;
                    }
                    log::info!("bridge: Blerp window: {bare} goes to the browser");
                    crate::system::ext::web::open_outside(url);
                    false
                })
                // Its own pages' pop-ups stay closed as before; others go to the browser.
                .with_new_window_req_handler(|url, _| {
                    if !super::blerp_may_open(&url) {
                        crate::system::ext::web::open_outside(url);
                    }
                    wry::NewWindowResponse::Deny
                })
                .with_ipc_handler(move |req| {
                    if req.body().contains("\"kciktv-diag\"") {
                        log::info!("bridge: Blerp window on Kick: {}", req.body());
                        return;
                    }
                    if let Some(report) = super::parse_blerp_ipc(req.body()) {
                        points.borrow_mut().push_back(report);
                    }
                })
                .with_focused(true)
                .build(&Host(host));
            let view = match built {
                Ok(v) => v,
                Err(e) => {
                    destroy(host);
                    log::warn!("bridge: WebView2 could not start for Blerp: {e}");
                    return;
                }
            };
            // The saved Blerp session, and Kick's sign-in (Blerp reads it when linking the account).
            for c in &open.session {
                let cookie = wry::cookie::Cookie::build((c.name.clone(), c.value.clone()))
                    .domain(c.domain.clone())
                    .path(if c.path.is_empty() {
                        "/".to_string()
                    } else {
                        c.path.clone()
                    })
                    .http_only(c.http_only)
                    .secure(c.secure)
                    .build();
                if let Err(e) = view.set_cookie(&cookie) {
                    log::debug!("bridge: a Blerp cookie was refused: {e}");
                }
            }
            let kick = self.kick_profile_cookies();
            give_kick_session(&view, &kick, open.kick_token.as_deref());
            if let Ok(seen) = view.cookies_for_url("https://id.kick.com/") {
                log::info!(
                    "bridge: the Blerp window holds {} cookies for id.kick.com, sign-in among them: {}",
                    seen.len(),
                    seen.iter().any(|c| c.name() == "session_token")
                );
            }
            if let Err(e) = view.load_url(&open.url) {
                log::warn!("bridge: the Blerp window could not load its page: {e}");
            }
            log::info!("bridge: Blerp window open");
            let mut session = open.session;
            session.sort();
            self.blerp = Some(BlerpWindow {
                host,
                view,
                events: open.events,
                session,
                next_poll: Instant::now() + BLERP_POLL,
                popup: open.anchor.is_some(),
                hidden_at: None,
                kick_token: token,
            });
        }

        /// Opens (or brings back) a web extension's panel.
        fn open_ext(&mut self, open: ExtOpen) {
            let anchor = open.anchor.unwrap_or_else(|| centre_of(open.near));
            if let Some(e) = self.exts.get_mut(&open.id) {
                e.events = open.events;
                e.hidden_at = None;
                let (x, y, w, h) = popup_rect(anchor, open.size);
                let script = format!(
                    "window.kciktv && (window.kciktv.__context({ctx}), window.kciktv.__shown());",
                    ctx = open.context
                );
                // SAFETY: our own window.
                unsafe {
                    let _ = SetWindowPos(e.host, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
                    let _ = ShowWindow(e.host, SW_SHOW);
                    let _ = SetForegroundWindow(e.host);
                }
                let _ = e.view.evaluate_script(&script);
                return;
            }
            let host = match popup_host(anchor, open.size) {
                Ok(h) => h,
                Err(e) => {
                    log::warn!("bridge: extension {}: no window: {e}", open.id);
                    return;
                }
            };
            let context = self.ext_contexts.entry(open.id.clone()).or_insert_with(|| {
                WebContext::new(open.data_dir.as_ref().map(|d| d.join("webview")))
            });
            let dir = open.dir.clone();
            let calls = self.ext_calls.clone();
            let id = open.id.clone();
            let entry = open.entry.trim_start_matches('/').to_string();
            let built = WebViewBuilder::new_with_web_context(context)
                .with_additional_browser_args(EXT_ARGS)
                .with_devtools(cfg!(debug_assertions))
                .with_initialization_script_for_main_only(
                    EXT_BRIDGE_JS.replace("__CONTEXT__", &open.context),
                    true,
                )
                .with_custom_protocol("kext".into(), move |_, request| {
                    ext_file(&dir, request.uri().path())
                })
                .with_ipc_handler(move |req| {
                    calls
                        .borrow_mut()
                        .push_back((id.clone(), req.body().to_string()));
                })
                .with_url(format!("http://kext.localhost/{entry}"))
                .with_focused(true)
                .build(&Host(host));
            let view = match built {
                Ok(v) => v,
                Err(e) => {
                    destroy(host);
                    log::warn!(
                        "bridge: extension {}: WebView2 could not start: {e}",
                        open.id
                    );
                    return;
                }
            };
            let storage = open.data_dir.as_ref().map(|d| d.join("storage.json"));
            log::info!("bridge: extension {} open", open.id);
            self.exts.insert(
                open.id,
                ExtWindow {
                    host,
                    view,
                    events: open.events,
                    storage,
                    hidden_at: None,
                },
            );
        }

        /// Handles the panels' calls, hides dismissed ones, closes long-hidden ones.
        fn ext_tick(&mut self, dismissed: &[isize]) {
            let calls: Vec<(String, String)> = self.ext_calls.borrow_mut().drain(..).collect();
            for (id, body) in calls {
                self.ext_call(&id, &body);
            }
            let now = Instant::now();
            for e in self.exts.values_mut() {
                if e.hidden_at.is_none() && dismissed.contains(&(e.host.0 as isize)) {
                    hide_ext(e, now);
                }
            }
            let stale: Vec<String> = self
                .exts
                .iter()
                .filter(|(_, e)| {
                    e.hidden_at
                        .is_some_and(|at| at.elapsed() >= keep_hidden())
                })
                .map(|(id, _)| id.clone())
                .collect();
            for id in stale {
                if let Some(e) = self.exts.remove(&id) {
                    let host = e.host;
                    drop(e.view);
                    destroy(host);
                    log::info!("bridge: extension {id} closed");
                }
                self.ext_contexts.remove(&id);
            }
        }

        /// One `window.kciktv` call (`{id, op, …}`), answered in the page.
        fn ext_call(&mut self, ext: &str, body: &str) {
            let Some(e) = self.exts.get_mut(ext) else {
                return;
            };
            let Ok(msg) = serde_json::from_str::<serde_json::Value>(body) else {
                return;
            };
            let Some(call) = msg.get("id").and_then(|v| v.as_u64()) else {
                return;
            };
            let op = msg.get("op").and_then(|v| v.as_str()).unwrap_or_default();
            let result: Result<serde_json::Value, String> = match op {
                "storage.get" | "storage.set" | "storage.remove" | "storage.keys" => {
                    ext_storage(e.storage.as_deref(), op, &msg)
                }
                "badge" => {
                    let text = msg.get("text").and_then(|t| t.as_str()).map(str::to_string);
                    (e.events)(ExtEvent::Badge(text));
                    Ok(serde_json::Value::Null)
                }
                "openUrl" => match msg.get("url").and_then(|u| u.as_str()) {
                    Some(url) if url.starts_with("https://") || url.starts_with("http://") => {
                        (e.events)(ExtEvent::OpenUrl(url.to_string()));
                        Ok(serde_json::Value::Null)
                    }
                    _ => Err("only http(s) links open".into()),
                },
                "close" => {
                    hide_ext(e, Instant::now());
                    Ok(serde_json::Value::Null)
                }
                other => Err(format!("unknown call {other}")),
            };
            let (ok, value) = match result {
                Ok(v) => (true, v),
                Err(why) => (false, serde_json::Value::from(why)),
            };
            let _ = e.view.evaluate_script(&format!(
                "window.kciktv && window.kciktv.__reply({call}, {ok}, {value});"
            ));
        }

        /// The popup was dismissed: it hides (the page stays loaded for next time) and reports its session.
        fn hide_blerp(&mut self) {
            self.poll_blerp();
            let Some(b) = self.blerp.as_mut() else { return };
            // SAFETY: our own window.
            unsafe {
                let _ = ShowWindow(b.host, SW_HIDE);
            }
            b.hidden_at = Some(Instant::now());
            (b.events)(BlerpEvent::Closed);
        }

        /// Reads the Blerp window's cookies and reports a changed session.
        fn poll_blerp(&mut self) {
            let Some(b) = self.blerp.as_mut() else { return };
            b.next_poll = Instant::now() + BLERP_POLL;
            let cookies = match b.view.cookies() {
                Ok(c) => c,
                Err(e) => {
                    log::debug!("bridge: reading Blerp's cookies failed: {e}");
                    return;
                }
            };
            let mut session: Vec<SavedCookie> = cookies
                .iter()
                .filter(|c| c.domain().is_some_and(super::is_blerp_domain))
                .map(|c| SavedCookie {
                    name: c.name().to_string(),
                    value: c.value().to_string(),
                    domain: c.domain().unwrap_or_default().to_string(),
                    path: c.path().unwrap_or("/").to_string(),
                    http_only: c.http_only().unwrap_or(false),
                    secure: c.secure().unwrap_or(false),
                })
                .collect();
            session.sort();
            if session != b.session {
                b.session = session.clone();
                (b.events)(BlerpEvent::Session(session));
            }
        }

        fn close_blerp(&mut self, report: bool) {
            if report {
                self.poll_blerp();
            }
            let Some(b) = self.blerp.take() else { return };
            if report {
                (b.events)(BlerpEvent::Closed);
            }
            let host = b.host;
            drop(b.view);
            destroy(host);
            self.blerp_points.borrow_mut().clear();
            log::info!("bridge: Blerp window closed");
        }

        fn close_browser(&mut self, outcome: BrowserOutcome) {
            let Some(mut b) = self.browser.take() else {
                return;
            };
            if let Some(done) = b.done.take() {
                let _ = done.send(outcome);
            }
            if b.browse {
                // A sign-in made there is not kept (the hidden page drops it too before its next call).
                forget_session_cookies(&b.view);
                self.forget_session = true;
            }
            let host = b.host;
            drop(b.view);
            destroy(host);
            self.last_used = Instant::now();
            log::info!("bridge: sign-in window closed");
        }
    }

    /// Logs whether a kick.com page in the Blerp window sees Kick's sign-in cookie: names and yes/no only,
    /// never values.
    const BLERP_KICK_DIAG_JS: &str = r#"(function(){try{var h=location.hostname;if(h==="kick.com"||/\.kick\.com$/.test(h)){var n=document.cookie.split(";").map(function(c){return c.split("=")[0].trim()}).filter(Boolean);window.ipc.postMessage(JSON.stringify({kind:"kciktv-diag",host:h,path:location.pathname,session:n.indexOf("session_token")>=0,names:n}))}}catch(e){}})();"#;

    /// Sets Kick's sign-in (raw `token`) on a Blerp window's kick.com page from the page itself (WebView2's
    /// cookie manager doesn't reliably give private windows cookies), then reloads once for "Log in with Kick".
    fn kick_session_js(token: Option<&str>) -> String {
        let Some(token) = token.map(str::trim).filter(|t| !t.is_empty()) else {
            return String::new();
        };
        // Escaped: letters, digits and `-_.~%` only, safe inside the script's string.
        let value = super::cookie_escape(token);
        r#"(function(){try{var h=location.hostname;if(!(h==="kick.com"||/\.kick\.com$/.test(h)))return;
if(document.cookie.split(";").some(function(c){return c.trim().indexOf("session_token=")===0}))return;
var v="__VALUE__",f="; domain=.kick.com; path=/; secure; samesite=none";
document.cookie="session_token="+v+f;document.cookie="kick_session="+v+f;
var k="kciktv-kick-session";if(sessionStorage.getItem(k))return;sessionStorage.setItem(k,"1");
var r=new URLSearchParams(location.search).get("redirect");
if(location.pathname==="/login"&&r&&r.charAt(0)==="/"&&r.charAt(1)!=="/"){location.replace(r)}else{location.reload()}}catch(e){}})();"#
            .replace("__VALUE__", &value)
    }

    /// Gives the Blerp window every kick.com cookie of the app's Kick profile plus the sign-in itself (as Android's
    /// Blerp sheet does), so Blerp's "Log in with Kick" goes straight through.
    fn give_kick_session(
        view: &WebView,
        kick: &[wry::cookie::Cookie<'static>],
        token: Option<&str>,
    ) {
        let mut refused = 0;
        for c in kick {
            let cookie = wry::cookie::Cookie::build((c.name().to_string(), c.value().to_string()))
                .path(c.path().unwrap_or("/").to_string())
                .secure(true)
                .same_site(wry::cookie::SameSite::None)
                .http_only(c.http_only().unwrap_or(false))
                .domain(c.domain().unwrap_or("kick.com").to_string())
                .build();
            if view.set_cookie(&cookie).is_err() {
                refused += 1;
            }
        }
        let has_token = token.is_some_and(|t| !t.trim().is_empty());
        if let Some(token) = token.map(str::trim).filter(|t| !t.is_empty()) {
            let value = super::cookie_escape(token);
            for name in ["session_token", "kick_session"] {
                let cookie = wry::cookie::Cookie::build((name, value.clone()))
                    .domain(".kick.com")
                    .path("/")
                    .secure(true)
                    .same_site(wry::cookie::SameSite::None)
                    .build();
                if let Err(e) = view.set_cookie(&cookie) {
                    log::warn!(
                        "bridge: Kick's sign-in cookie was refused by the Blerp window: {e}"
                    );
                }
            }
        }
        log::info!(
            "bridge: Blerp window given {} Kick cookies ({refused} refused), sign-in: {has_token}",
            kick.len()
        );
    }

    /// Drops Kick's sign-in cookies on every kick.com host (Kasada's and the rest stay); returns whether
    /// there were any.
    fn forget_session_cookies(view: &WebView) -> bool {
        let cookies = view
            .cookies()
            .or_else(|_| view.cookies_for_url(KICK_HOME))
            .unwrap_or_default();
        let mut found = false;
        for c in cookies
            .iter()
            .filter(|c| super::is_session_cookie(c.name(), c.domain()))
        {
            found = true;
            let _ = view.delete_cookie(c);
        }
        found
    }

    fn parse_ipc(body: &str) -> Option<Event> {
        let v: serde_json::Value = serde_json::from_str(body).ok()?;
        match v.get("kind")?.as_str()? {
            "ready" => Some(Event::Ready {
                kpsdk: v.get("kpsdk").and_then(|b| b.as_bool()).unwrap_or(false),
                ms: v.get("ms").and_then(|m| m.as_u64()).unwrap_or(0),
                events: v
                    .get("events")
                    .and_then(|e| e.as_str())
                    .unwrap_or("")
                    .to_string(),
            }),
            "reply" => {
                let id = v.get("id")?.as_u64()?;
                let result = match v.get("error").and_then(|e| e.as_str()) {
                    Some(e) => Err(format!("the page's request failed: {e}")),
                    None => Ok(Reply {
                        status: v.get("status").and_then(|s| s.as_u64()).unwrap_or(0) as u16,
                        headers: v
                            .get("headers")
                            .and_then(|h| h.as_array())
                            .map(|a| {
                                a.iter()
                                    .filter_map(|p| {
                                        Some((
                                            p.get(0)?.as_str()?.to_string(),
                                            p.get(1)?.as_str()?.to_string(),
                                        ))
                                    })
                                    .collect()
                            })
                            .unwrap_or_default(),
                        body: v
                            .get("body")
                            .and_then(|b| b.as_str())
                            .unwrap_or("")
                            .to_string(),
                    }),
                };
                Some(Event::Reply { id, result })
            }
            _ => None,
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn ipc_messages() {
            let Some(Event::Ready {
                kpsdk: true,
                ms: 420,
                ..
            }) = parse_ipc(r#"{"kind":"ready","kpsdk":true,"ms":420,"events":""}"#)
            else {
                panic!("ready")
            };
            let Some(Event::Reply {
                id: 3,
                result: Ok(r),
            }) = parse_ipc(
                r#"{"kind":"reply","id":3,"status":422,"headers":[["x-kpsdk-ct","a"]],"body":"{}"}"#,
            )
            else {
                panic!("reply")
            };
            assert_eq!(
                (r.status, r.header("X-KPSDK-CT"), r.body.as_str()),
                (422, Some("a"), "{}")
            );
            let Some(Event::Reply {
                id: 4,
                result: Err(_),
            }) = parse_ipc(r#"{"kind":"reply","id":4,"error":"TypeError"}"#)
            else {
                panic!("error")
            };
            assert!(parse_ipc("nope").is_none());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoding_and_challenges() {
        assert_eq!(percent_decode("123%7Cabc"), "123|abc");
        assert_eq!(percent_decode("a%7"), "a%7");
        assert_eq!(percent_decode("%"), "%");
        let r = Reply {
            status: 429,
            headers: vec![("X-Kpsdk-Ct".into(), "x".into())],
            body: String::new(),
        };
        assert!(r.is_kasada_challenge());
        assert!(
            !Reply {
                status: 429,
                ..Default::default()
            }
            .is_kasada_challenge()
        );
    }

    #[test]
    fn session_cookies() {
        assert!(is_session_cookie("session_token", Some(".kick.com")));
        assert!(is_session_cookie("kick_session", Some("web.kick.com")));
        assert!(is_session_cookie("session_token", None));
        assert!(!is_session_cookie("session_token", Some("notkick.com")));
        assert!(!is_session_cookie("KP_UIDz", Some(".kick.com")));
    }

    #[test]
    fn blerp_bits() {
        assert_eq!(
            parse_blerp_ipc(r#"{"kind":"blerp-points","points":1250,"manual":true}"#),
            Some((1250, Some(true)))
        );
        assert_eq!(
            parse_blerp_ipc(r#"{"kind":"blerp-points","points":7}"#),
            Some((7, None))
        );
        assert_eq!(parse_blerp_ipc(r#"{"kind":"reply","id":1}"#), None);
        assert_eq!(parse_blerp_ipc("nope"), None);
        assert!(is_blerp_domain(".blerp.com"));
        assert!(is_blerp_domain("api.blerp.com"));
        assert!(!is_blerp_domain("notblerp.com"));
        assert_eq!(cookie_escape("123|abc-_.~"), "123%7Cabc-_.~");
        for ok in [
            "about:blank",
            "https://blerp.com/x/eddie",
            "https://api.blerp.com/graphql",
            "https://kick.com/",
            "https://id.kick.com/oauth/authorize?x=1",
            "https://accounts.google.com/o/oauth2",
        ] {
            assert!(blerp_may_open(ok), "{ok}");
        }
        for bad in [
            "http://blerp.com/",
            "https://evil.com/",
            "https://blerp.com.evil.com/",
            "https://evil.com\\@blerp.com/",
            "https://kick.com@evil.com/",
            "file:///C:/Windows/win.ini",
            "data:text/html,x",
            "javascript:alert(1)",
        ] {
            assert!(!blerp_may_open(bad), "{bad}");
        }
    }
}

//! The HTTP transport every Kick call goes through: default headers, the optional proxy (all
//! kick.com traffic or only the geo-blocked paths), and the 401 report that ends a dead session.

use crate::error::{Error, Result};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

/// The HTTP client underneath: wreq (Chrome's TLS/HTTP2 fingerprint) with the `browser-tls` feature, else
/// reqwest (rustls). Both have the same API.
#[cfg(feature = "browser-tls")]
pub(crate) use wreq as net;
#[cfg(not(feature = "browser-tls"))]
pub(crate) use reqwest as net;

/// Desktop Chrome on Android: what Kick's web API answers like a browser.
pub const USER_AGENT: &str = "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Mobile Safari/537.36 OPR/94.0.0.0";

pub const KICK_BASE: &str = "https://kick.com/";
pub const WEB_BASE: &str = "https://web.kick.com/";
pub const SEARCH_BASE: &str = "https://search.kick.com/";
pub const GITHUB_BASE: &str = "https://api.github.com/";
pub const BLERP_BASE: &str = "https://api.blerp.com/";

/// Only Kick's own hosts may go through the proxy; link previews and the like never do.
const PROXY_ELIGIBLE_HOSTS: [&str; 3] = ["kick.com", "web.kick.com", "search.kick.com"];
/// Paths Kick geo-blocks per channel or video: the default proxy scope. Other 403s (a gambling
/// category in some countries) are retried through the proxy (see [`HttpClient::send_reporting`]).
const CRITICAL_PROXY_PATH_PREFIXES: [&str; 4] = ["/api/v2/channels/", "/api/v1/channels/", "/api/v1/video/", "/api/v1/stream/"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum Method {
    #[default]
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

impl Method {
    fn as_reqwest(self) -> net::Method {
        match self {
            Method::Get => net::Method::GET,
            Method::Post => net::Method::POST,
            Method::Put => net::Method::PUT,
            Method::Patch => net::Method::PATCH,
            Method::Delete => net::Method::DELETE,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Header {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, Default)]
pub struct Request {
    pub method: Method,
    pub url: String,
    pub query: Vec<(String, String)>,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
    pub timeout: Option<Duration>,
    /// Never through the proxy (asking how Kick treats this connection's own region).
    pub direct: bool,
    /// Through the proxy even outside its scope (a retry after Kick refused it here).
    pub force_proxy: bool,
}

impl Request {
    pub fn new(method: Method, url: impl Into<String>) -> Self {
        Request { method, url: url.into(), ..Default::default() }
    }
    pub fn get(url: impl Into<String>) -> Self {
        Self::new(Method::Get, url)
    }
    pub fn post(url: impl Into<String>) -> Self {
        Self::new(Method::Post, url)
    }
    pub fn header(mut self, name: &str, value: impl Into<String>) -> Self {
        self.headers.retain(|(n, _)| !n.eq_ignore_ascii_case(name));
        self.headers.push((name.to_string(), value.into()));
        self
    }
    /// The token goes out verbatim (`Bearer ...`).
    pub fn auth(self, token: Option<&str>) -> Self {
        match token.filter(|t| !t.is_empty()) {
            Some(t) => self.header("Authorization", t),
            None => self,
        }
    }
    pub fn query(mut self, name: &str, value: impl ToString) -> Self {
        self.query.push((name.to_string(), value.to_string()));
        self
    }
    pub fn query_opt(self, name: &str, value: Option<impl ToString>) -> Self {
        match value {
            Some(v) => self.query(name, v),
            None => self,
        }
    }
    pub fn json(mut self, body: impl Into<String>) -> Self {
        self.body = Some(body.into());
        self.header("Content-Type", "application/json")
    }
    pub fn json_value(self, body: &serde_json::Value) -> Self {
        self.json(body.to_string())
    }
    /// The Referer and Origin kick.com's write endpoints check.
    pub fn kick_origin(self) -> Self {
        self.header("Referer", "https://kick.com/").header("Origin", "https://kick.com")
    }
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }
    /// Sent without the proxy whatever its scope.
    pub fn direct(mut self) -> Self {
        self.direct = true;
        self
    }
    pub fn full_url(&self) -> String {
        match url::Url::parse(&self.url) {
            Ok(mut url) if !self.query.is_empty() => {
                url.query_pairs_mut().extend_pairs(self.query.iter().map(|(k, v)| (k.as_str(), v.as_str())));
                url.to_string()
            }
            _ => self.url.clone(),
        }
    }
}

/// What came back: status, headers and the body as text (Kick only answers in text).
#[derive(Debug, Clone)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct HttpReply {
    pub status: u16,
    pub headers: Vec<Header>,
    pub body: String,
}

impl HttpReply {
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|h| h.name.eq_ignore_ascii_case(name)).map(|h| h.value.as_str())
    }
    pub fn json<T: serde::de::DeserializeOwned>(&self) -> Result<T> {
        serde_json::from_str(&self.body).map_err(|e| Error::Decode(e.to_string()))
    }
    /// The body decoded, or an [`Error::Status`] when the call failed.
    pub fn into_json<T: serde::de::DeserializeOwned>(self) -> Result<T> {
        if !self.is_success() {
            return Err(Error::Status { status: self.status, body: self.body });
        }
        self.json()
    }
    pub fn into_ok(self) -> Result<()> {
        if !self.is_success() {
            return Err(Error::Status { status: self.status, body: self.body });
        }
        Ok(())
    }
}

/// Logs a refusal with what tells its cause apart: the body's start (Kick JSON, a Cloudflare page)
/// and the headers a rate limit or bot check sends.
fn log_refusal(what: &str, reply: &HttpReply) {
    let body: String = reply.body.chars().take(240).collect::<String>().replace(['\r', '\n'], " ");
    let marks: Vec<String> = ["retry-after", "cf-mitigated", "server", "x-kpsdk-ct"]
        .iter()
        .filter_map(|name| reply.header(name).map(|v| format!("{name}={v}")))
        .collect();
    log::warn!("{what} -> {} [{}] {body}", reply.status, marks.join(" "));
}

/// A binary answer: status and bytes.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct BytesReply {
    pub status: u16,
    pub bytes: Vec<u8>,
}

impl BytesReply {
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ProxyKind {
    Http,
    #[default]
    Socks5,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ProxyScope {
    /// Only the paths Kick geo-blocks.
    #[default]
    Critical,
    /// Everything on Kick's hosts.
    All,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ProxySettings {
    pub enabled: bool,
    pub kind: ProxyKind,
    pub scope: ProxyScope,
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub password: Option<String>,
}

impl ProxySettings {
    pub fn is_configured(&self) -> bool {
        self.enabled && !self.host.trim().is_empty() && self.port != 0
    }

    fn proxy(&self) -> Result<net::Proxy> {
        let user = self.username.as_deref().filter(|u| !u.is_empty());
        let pass = self.password.as_deref().unwrap_or("");
        let url = match self.kind {
            // socks5h: the proxy resolves names, so a geo-blocked DNS answer can't leak.
            ProxyKind::Socks5 => match user {
                Some(u) => format!(
                    "socks5h://{}:{}@{}:{}",
                    urlencoding::encode(u),
                    urlencoding::encode(pass),
                    self.host.trim(),
                    self.port
                ),
                None => format!("socks5h://{}:{}", self.host.trim(), self.port),
            },
            ProxyKind::Http => format!("http://{}:{}", self.host.trim(), self.port),
        };
        let mut proxy = net::Proxy::all(&url).map_err(|e| Error::Config(e.to_string()))?;
        if self.kind == ProxyKind::Http {
            if let Some(u) = user {
                proxy = proxy.basic_auth(u, pass);
            }
        }
        Ok(proxy)
    }

    fn applies_to(&self, url: &url::Url) -> bool {
        self.eligible(url)
            && (self.scope == ProxyScope::All || CRITICAL_PROXY_PATH_PREFIXES.iter().any(|p| url.path().starts_with(p)))
    }

    /// A Kick host and a proxy to send it through, whatever the scope.
    fn eligible(&self, url: &url::Url) -> bool {
        self.is_configured() && url.host_str().is_some_and(|h| PROXY_ELIGIBLE_HOSTS.contains(&h))
    }
}

/// Kasada's answer to a client without a browser's proof (`x-kpsdk-*` headers): 429 with
/// `x-kpsdk-ct` / `x-kpsdk-r`. Kick's own rate limit is a 429 without them.
pub fn is_kasada_challenge(status: u16, headers: &[Header]) -> bool {
    status == 429 && headers.iter().any(|h| h.name.eq_ignore_ascii_case("x-kpsdk-ct") || h.name.eq_ignore_ascii_case("x-kpsdk-r"))
}

/// A bot-protection refusal a browser gets past: Kasada's challenge, or the bare 429 "Request
/// blocked by security policy." that sometimes comes instead.
pub fn is_bot_block(reply: &HttpReply) -> bool {
    is_kasada_challenge(reply.status, &reply.headers) || (reply.status == 429 && reply.body.contains("blocked by security policy"))
}

pub type RelayFuture = Pin<Box<dyn Future<Output = Result<HttpReply>> + Send>>;

/// Resends a request from somewhere Kasada lets through (the desktop's hidden kick.com browser). Only
/// asked after a Kasada challenge; its answer replaces the challenge, its error keeps it.
pub trait ChallengeRelay: Send + Sync {
    fn relay(&self, req: Request) -> RelayFuture;
}

/// Hosts a relay may be asked to repeat a request for.
fn relayable(url: &str) -> bool {
    url::Url::parse(url).ok().and_then(|u| u.host_str().map(|h| matches!(h, "kick.com" | "web.kick.com" | "websockets.kick.com"))).unwrap_or(false)
}

/// Told when Kick rejects a token (401 on kick.com/web.kick.com), so the app can sign out.
pub trait UnauthorizedHandler: Send + Sync {
    fn on_unauthorized(&self, auth_header: Option<String>, url: String);
}

/// The request that tells whether the token itself is still valid: always reported.
pub fn is_session_check(url: &url::Url) -> bool {
    url.host_str() == Some("kick.com") && url.path() == "/api/v1/user"
}

pub struct HttpClient {
    direct: net::Client,
    proxied: RwLock<Option<(ProxySettings, net::Client)>>,
    unauthorized: RwLock<Option<Arc<dyn UnauthorizedHandler>>>,
    last_unauthorized: Mutex<Option<Instant>>,
    relay: RwLock<Option<Arc<dyn ChallengeRelay>>>,
    /// See [`HttpClient::mark_geo_blocked`].
    geo_blocked: RwLock<std::collections::HashSet<String>>,
}

fn builder() -> net::ClientBuilder {
    // With Chrome's fingerprint go Chrome's own headers (its user agent among them), so the two agree.
    #[cfg(feature = "browser-tls")]
    let builder = net::Client::builder().emulation(wreq_util::Emulation::Chrome147);
    #[cfg(not(feature = "browser-tls"))]
    let builder = net::Client::builder().user_agent(USER_AGENT);
    builder
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(30))
        .gzip(true)
        .brotli(true)
}

impl Default for HttpClient {
    fn default() -> Self {
        Self::new()
    }
}

impl HttpClient {
    pub fn new() -> Self {
        HttpClient {
            direct: builder().build().expect("TLS backend"),
            proxied: RwLock::new(None),
            unauthorized: RwLock::new(None),
            last_unauthorized: Mutex::new(None),
            relay: RwLock::new(None),
            geo_blocked: RwLock::new(Default::default()),
        }
    }

    /// Applies new proxy settings to the next request; open pooled connections to the old route
    /// are dropped with the old client.
    pub fn set_proxy(&self, settings: ProxySettings) -> Result<()> {
        let next = if settings.is_configured() {
            let client = builder().proxy(settings.proxy()?).build().map_err(|e| Error::Config(e.to_string()))?;
            Some((settings, client))
        } else {
            None
        };
        *self.proxied.write().unwrap() = next;
        Ok(())
    }

    pub fn proxy(&self) -> ProxySettings {
        self.proxied.read().unwrap().as_ref().map(|(s, _)| s.clone()).unwrap_or_default()
    }

    pub fn set_unauthorized_handler(&self, handler: Option<Arc<dyn UnauthorizedHandler>>) {
        *self.unauthorized.write().unwrap() = handler;
    }

    /// Where a request Kasada challenged is sent again (none: the challenge is the answer).
    pub fn set_challenge_relay(&self, relay: Option<Arc<dyn ChallengeRelay>>) {
        *self.relay.write().unwrap() = relay;
    }

    /// A one-off request through `settings` even when the proxy is off (the settings "test" button);
    /// returns the round trip in ms.
    pub async fn test_proxy(settings: &ProxySettings, url: &str) -> Result<u64> {
        let mut s = settings.clone();
        s.enabled = true;
        let client = builder()
            .proxy(s.proxy()?)
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(8))
            .build()
            .map_err(|e| Error::Config(e.to_string()))?;
        let start = Instant::now();
        let reply = client.get(url).send().await.map_err(Error::from_reqwest)?;
        let _ = reply.bytes().await;
        Ok(start.elapsed().as_millis() as u64)
    }

    pub async fn send(&self, req: Request) -> Result<HttpReply> {
        Ok(self.send_reporting(req).await?.0)
    }

    /// Also returns whether Kick refused it here (a 403 outside the proxy's scope) and it went through the proxy.
    pub async fn send_reporting(&self, req: Request) -> Result<(HttpReply, bool)> {
        let relay = self.relay.read().unwrap().clone().filter(|_| relayable(&req.url));
        let again = relay.as_ref().map(|_| req.clone());
        let geo_retry = self.proxy_fallback(&req).then(|| req.clone());
        let what = format!("{} {}", format!("{:?}", req.method).to_uppercase(), req.url);
        let started = Instant::now();
        let (reply, headers) = self.dispatch(req).await?;
        let head_at = started.elapsed();
        let status = reply.status().as_u16();
        let body = reply.text().await.map_err(Error::from_reqwest)?;
        if started.elapsed() > Duration::from_secs(3) {
            // Where a slow request spent its time: before the answer began, or in its body.
            log::warn!("slow {what}: {status} headers after {head_at:?}, done after {:?}", started.elapsed());
        }
        let reply = HttpReply { status, headers, body };
        if status >= 400 && status != 404 {
            log_refusal(&what, &reply);
        }
        // Geo-blocked outside the proxy's scope (a category's live list…): once more through it.
        if let Some(mut req) = geo_retry.filter(|_| status == 403 && !is_bot_block(&reply)) {
            log::info!("{what} was refused (403): trying it through the proxy");
            req.force_proxy = true;
            let (reply, headers) = self.dispatch(req).await?;
            let status = reply.status().as_u16();
            let body = reply.text().await.map_err(Error::from_reqwest)?;
            return Ok((HttpReply { status, headers, body }, true));
        }
        if let (Some(relay), Some(req)) = (relay, again) {
            if is_bot_block(&reply) {
                log::info!("Kasada challenged {} {}: sending it through the relay", format!("{:?}", req.method).to_uppercase(), req.url);
                match relay.relay(req).await {
                    Ok(relayed) => return Ok((relayed, false)),
                    Err(e) => log::warn!("the relay failed: {e}"),
                }
            }
        }
        Ok((reply, false))
    }

    /// Remembers something Kick refused here (a category: `category:<id>`, `category:<slug>`) so its
    /// other calls go straight through the proxy.
    pub fn mark_geo_blocked(&self, key: String) {
        self.geo_blocked.write().unwrap().insert(key);
    }

    pub fn is_geo_blocked(&self, key: &str) -> bool {
        self.geo_blocked.read().unwrap().contains(key)
    }

    /// Like [`send`](Self::send), for binary bodies (pictures): the status and the raw bytes.
    pub async fn send_bytes(&self, req: Request) -> Result<BytesReply> {
        let (reply, _) = self.dispatch(req).await?;
        let status = reply.status().as_u16();
        let bytes = reply.bytes().await.map_err(Error::from_reqwest)?.to_vec();
        Ok(BytesReply { status, bytes })
    }

    /// A GET to Kick outside the proxy's scope while one is set: refused here, it may pass there.
    fn proxy_fallback(&self, req: &Request) -> bool {
        if req.method != Method::Get || req.direct || req.force_proxy {
            return false;
        }
        let Ok(url) = url::Url::parse(&req.url) else { return false };
        self.proxied.read().unwrap().as_ref().is_some_and(|(s, _)| s.eligible(&url) && !s.applies_to(&url))
    }

    async fn dispatch(&self, req: Request) -> Result<(net::Response, Vec<Header>)> {
        let mut url = url::Url::parse(&req.url).map_err(|e| Error::Config(format!("{}: {e}", req.url)))?;
        if !req.query.is_empty() {
            let mut pairs = url.query_pairs_mut();
            for (k, v) in &req.query {
                pairs.append_pair(k, v);
            }
        }
        let client = {
            let proxied = self.proxied.read().unwrap();
            match proxied.as_ref() {
                Some((settings, client))
                    if !req.direct && (settings.applies_to(&url) || (req.force_proxy && settings.eligible(&url))) =>
                {
                    client.clone()
                }
                _ => self.direct.clone(),
            }
        };
        let mut builder = client.request(req.method.as_reqwest(), url.as_str());
        let mut has_accept = false;
        let mut auth_header = None;
        for (name, value) in &req.headers {
            if name.eq_ignore_ascii_case("accept") {
                has_accept = true;
            }
            if name.eq_ignore_ascii_case("authorization") {
                auth_header = Some(value.clone());
            }
            builder = builder.header(name, value);
        }
        if !has_accept {
            builder = builder.header("Accept", "application/json");
        }
        if let Some(body) = req.body {
            builder = builder.body(body);
        }
        if let Some(t) = req.timeout {
            builder = builder.timeout(t);
        }
        let reply = builder.send().await.map_err(Error::from_reqwest)?;
        let headers = reply
            .headers()
            .iter()
            .map(|(k, v)| Header { name: k.as_str().to_string(), value: String::from_utf8_lossy(v.as_bytes()).into_owned() })
            .collect();
        if reply.status().as_u16() == 401 {
            self.report_unauthorized(auth_header, &url);
        }
        Ok((reply, headers))
    }

    fn report_unauthorized(&self, auth_header: Option<String>, url: &url::Url) {
        if auth_header.as_deref().is_none_or(str::is_empty) {
            return;
        }
        if !matches!(url.host_str(), Some("kick.com" | "web.kick.com")) {
            return;
        }
        log::warn!("401 from {}{}", url.host_str().unwrap_or(""), url.path());
        // A burst of parallel 401s is reported once; the session check always is.
        {
            let mut last = self.last_unauthorized.lock().unwrap();
            let fresh = last.is_none_or(|t| t.elapsed() > Duration::from_secs(3));
            if !(is_session_check(url) || fresh) {
                return;
            }
            *last = Some(Instant::now());
        }
        let handler = self.unauthorized.read().unwrap().clone();
        if let Some(h) = handler {
            h.on_unauthorized(auth_header, url.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn critical_scope_proxies_only_geo_blocked_paths() {
        let s = ProxySettings { enabled: true, host: "1.2.3.4".into(), port: 1080, ..Default::default() };
        assert!(s.applies_to(&url::Url::parse("https://kick.com/api/v2/channels/xqc").unwrap()));
        assert!(!s.applies_to(&url::Url::parse("https://kick.com/emotes/xqc").unwrap()));
        assert!(!s.applies_to(&url::Url::parse("https://example.com/api/v2/channels/x").unwrap()));
        assert!(!s.applies_to(&url::Url::parse("https://kick.com/api/v1/subcategories/slots").unwrap()));
        assert!(!s.applies_to(&url::Url::parse("https://kick.com/api/v1/livestreams").unwrap()));
        assert!(s.eligible(&url::Url::parse("https://kick.com/api/v1/livestreams").unwrap()));
        let all = ProxySettings { scope: ProxyScope::All, ..s };
        assert!(all.applies_to(&url::Url::parse("https://search.kick.com/multi_search").unwrap()));
    }

    #[test]
    fn kasada_challenges_and_relay_hosts() {
        let h = |n: &str| vec![Header { name: n.into(), value: "x".into() }];
        assert!(is_kasada_challenge(429, &h("X-Kpsdk-Ct")));
        assert!(is_kasada_challenge(429, &h("x-kpsdk-r")));
        assert!(!is_kasada_challenge(429, &h("retry-after")));
        assert!(!is_kasada_challenge(200, &h("x-kpsdk-ct")));
        let blocked = HttpReply { status: 429, headers: vec![], body: r#"{"error": "Request blocked by security policy."}"#.into() };
        assert!(is_bot_block(&blocked));
        assert!(!is_bot_block(&HttpReply { status: 429, headers: vec![], body: "Too Many Attempts.".into() }));
        assert!(relayable("https://kick.com/api/v2/channels/x/follow"));
        assert!(!relayable("https://api.github.com/repos"));
        let r = Request::get("https://kick.com/a").query("b", "c d");
        assert_eq!(r.full_url(), "https://kick.com/a?b=c+d");
    }
}

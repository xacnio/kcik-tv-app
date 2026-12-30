//! The Android app's core, reached from Kotlin through the UniFFI bindings in
//! `uniffi.kciktv_mobile` (and `uniffi.kciktv_core` for the core's own types).

use kciktv_core::http::{
    BytesReply, ChallengeRelay, Header, HttpClient, HttpReply, ProxySettings, RelayFuture, Request, UnauthorizedHandler,
};
use kciktv_core::{Endpoint, Error};
use std::sync::{Arc, LazyLock};

uniffi::setup_scaffolding!();

mod api;
mod blerp;
mod chat;
mod content;
mod messenger;
mod wireguard;
pub use api::*;
pub use chat::*;
pub use content::*;
pub use messenger::*;

/// One client for the whole process: one connection pool, one proxy setting.
static CLIENT: LazyLock<HttpClient> = LazyLock::new(HttpClient::new);

pub fn client() -> &'static HttpClient {
    &CLIENT
}

#[uniffi::export(async_runtime = "tokio")]
pub async fn send(endpoint: Endpoint) -> Result<HttpReply, Error> {
    CLIENT.send(endpoint.request()).await
}

/// Goes through the API client because Kick refuses OkHttp's TLS fingerprint (429 "Request blocked by
/// security policy") after a burst such as a page of thumbnails.
#[uniffi::export(async_runtime = "tokio")]
pub async fn fetch_bytes(url: String) -> Result<BytesReply, Error> {
    CLIENT.send_bytes(Request::get(url).header("Accept", "image/avif,image/webp,image/apng,image/*,*/*;q=0.8")).await
}

/// Applies the proxy settings to the next request.
#[uniffi::export]
pub fn set_proxy(settings: ProxySettings) -> Result<(), Error> {
    CLIENT.set_proxy(settings)
}

/// Screenshots with made-up data: every request goes to the demo server at `base` (`scripts/demo`); `None`
/// turns it off.
#[uniffi::export]
pub fn set_demo_server(base: Option<String>) {
    kciktv_core::http::set_demo_server(base);
}

/// One request to `url` through `settings`, on or off; the round trip in milliseconds.
#[uniffi::export(async_runtime = "tokio")]
pub async fn test_proxy(settings: ProxySettings, url: String) -> Result<u64, Error> {
    HttpClient::test_proxy(&settings, &url).await
}

/// Told when Kick rejects the session's token.
#[uniffi::export(with_foreign)]
pub trait SessionListener: Send + Sync {
    fn on_unauthorized(&self, auth_header: Option<String>, url: String);
}

struct ForeignUnauthorized(Arc<dyn SessionListener>);

impl UnauthorizedHandler for ForeignUnauthorized {
    fn on_unauthorized(&self, auth_header: Option<String>, url: String) {
        self.0.on_unauthorized(auth_header, url);
    }
}

#[uniffi::export]
pub fn set_session_listener(listener: Option<Arc<dyn SessionListener>>) {
    CLIENT.set_unauthorized_handler(
        listener.map(|l| Arc::new(ForeignUnauthorized(l)) as Arc<dyn UnauthorizedHandler>),
    );
}

/// Resends a Kasada-challenged request (429 with `x-kpsdk-*`) from the app's hidden kick.com WebView, whose own
/// Kasada script signs it. Only asked after a challenge, only for kick.com hosts.
#[uniffi::export(with_foreign)]
#[async_trait::async_trait]
pub trait KasadaRelay: Send + Sync {
    /// `url` includes the query; none when the WebView could not send it.
    async fn relay(&self, method: String, url: String, headers: Vec<Header>, body: Option<String>) -> Option<HttpReply>;
}

struct ForeignRelay(Arc<dyn KasadaRelay>);

impl ChallengeRelay for ForeignRelay {
    fn relay(&self, req: Request) -> RelayFuture {
        let relay = self.0.clone();
        Box::pin(async move {
            let method = format!("{:?}", req.method).to_uppercase();
            let url = req.full_url();
            let headers = req.headers.iter().map(|(name, value)| Header { name: name.clone(), value: value.clone() }).collect();
            relay.relay(method, url, headers, req.body.clone()).await.ok_or_else(|| Error::Other("the WebView could not send it".into()))
        })
    }
}

/// Where Kasada-challenged requests go again (none: the challenge is the answer).
#[uniffi::export]
pub fn set_kasada_relay(relay: Option<Arc<dyn KasadaRelay>>) {
    CLIENT.set_challenge_relay(relay.map(|r| Arc::new(ForeignRelay(r)) as Arc<dyn ChallengeRelay>));
}

/// Sends the core's log lines to logcat. Safe to call more than once.
#[uniffi::export]
pub fn init_logging(debug: bool) {
    #[cfg(target_os = "android")]
    android_logger::init_once(
        android_logger::Config::default()
            .with_tag("kciktv-core")
            .with_max_level(if debug { log::LevelFilter::Debug } else { log::LevelFilter::Info }),
    );
    #[cfg(not(target_os = "android"))]
    let _ = debug;
}

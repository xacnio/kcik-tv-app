//! The tokio runtime the core needs, next to GPUI's executor. Work spawned here is awaited from GPUI tasks
//! through a oneshot channel, which runs on any executor.

use kciktv_core::HttpClient;
use kciktv_core::api::KickApi;
use std::future::Future;
use std::sync::Arc;
use std::sync::LazyLock;

static RUNTIME: LazyLock<tokio::runtime::Runtime> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("kciktv-net")
        .enable_all()
        .build()
        .expect("tokio runtime")
});

static HTTP: LazyLock<Arc<HttpClient>> = LazyLock::new(|| Arc::new(HttpClient::new()));

pub fn handle() -> tokio::runtime::Handle {
    RUNTIME.handle().clone()
}

pub fn http() -> &'static HttpClient {
    &HTTP
}

/// The typed Kick API on the shared client, with the signed-in user's token.
pub fn api() -> KickApi {
    let api = KickApi::new(HTTP.clone());
    api.set_token(crate::account::session::token());
    api
}

/// Runs `future` on the tokio runtime; the returned future resolves with its output.
pub fn spawn<T: Send + 'static>(
    future: impl Future<Output = T> + Send + 'static,
) -> impl Future<Output = Option<T>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    RUNTIME.spawn(async move {
        let _ = tx.send(future.await);
    });
    async move { rx.await.ok() }
}

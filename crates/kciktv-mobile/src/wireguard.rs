//! In-process userspace WireGuard (`kciktv-tunnel`), no VPN permission or system VPN: it shows up as a SOCKS5
//! proxy on 127.0.0.1 that the proxy settings use. The `.conf` holds a private key: the app keeps it encrypted,
//! nothing of it is stored or logged here.

use kciktv_core::Error;
use kciktv_tunnel::{Tunnel, WireGuardConfig};
use std::sync::Mutex;

/// What a configuration connects to, for the settings row.
#[derive(uniffi::Record)]
pub struct WireGuardSummary {
    /// The server, `host:port`.
    pub endpoint: String,
    /// The tunnel's own address(es).
    pub address: String,
}

#[derive(uniffi::Record)]
pub struct WireGuardStatus {
    /// A tunnel runs (its SOCKS5 port is open).
    pub running: bool,
    pub handshake_done: bool,
    pub since_handshake_secs: Option<u64>,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    /// Why it did not start, or the last problem it saw.
    pub error: Option<String>,
}

struct State {
    tunnel: Option<Tunnel>,
    /// The configuration the running tunnel came from (a new one restarts it).
    conf: Option<String>,
    error: Option<String>,
}

static STATE: Mutex<State> = Mutex::new(State { tunnel: None, conf: None, error: None });

/// Checks a `.conf` text; its server and address when it is usable.
#[uniffi::export]
pub fn wireguard_check(conf: String) -> Result<WireGuardSummary, Error> {
    let parsed = WireGuardConfig::parse(&conf).map_err(|e| Error::Other(e.to_string()))?;
    Ok(WireGuardSummary { endpoint: parsed.endpoint().to_string(), address: parsed.address() })
}

/// The local SOCKS5 port of the tunnel for `conf`, starting it (and stopping one for another configuration)
/// when needed. Blocks while the server's name resolves: call it off the main thread.
#[uniffi::export]
pub fn wireguard_start(conf: String) -> Result<u16, Error> {
    let mut state = STATE.lock().unwrap();
    if state.conf.as_deref() == Some(conf.as_str()) {
        if let Some(tunnel) = state.tunnel.as_ref().filter(|t| !t.is_stopped()) {
            return Ok(tunnel.socks_port());
        }
    }
    if let Some(old) = state.tunnel.take() {
        old.stop();
    }
    state.conf = None;
    let started = WireGuardConfig::parse(&conf)
        .map_err(|e| e.to_string())
        .and_then(|c| Tunnel::start(c).map_err(|e| e.to_string()));
    match started {
        Ok(tunnel) => {
            let port = tunnel.socks_port();
            log::info!("wireguard: tunnel up, SOCKS5 on 127.0.0.1:{port}");
            state.tunnel = Some(tunnel);
            state.conf = Some(conf);
            state.error = None;
            Ok(port)
        }
        Err(e) => {
            log::warn!("wireguard: {e}");
            state.error = Some(e.clone());
            Err(Error::Other(e))
        }
    }
}

#[uniffi::export]
pub fn wireguard_stop() {
    let mut state = STATE.lock().unwrap();
    if let Some(tunnel) = state.tunnel.take() {
        tunnel.stop();
        log::info!("wireguard: tunnel stopped");
    }
    state.conf = None;
    state.error = None;
}

#[uniffi::export]
pub fn wireguard_status() -> WireGuardStatus {
    let state = STATE.lock().unwrap();
    match state.tunnel.as_ref().filter(|t| !t.is_stopped()) {
        Some(tunnel) => {
            let s = tunnel.status();
            WireGuardStatus {
                running: true,
                handshake_done: s.handshake_done,
                since_handshake_secs: s.since_handshake.map(|d| d.as_secs()),
                rx_bytes: s.rx_bytes,
                tx_bytes: s.tx_bytes,
                error: s.last_error,
            }
        }
        None => WireGuardStatus {
            running: false,
            handshake_done: false,
            since_handshake_secs: None,
            rx_bytes: 0,
            tx_bytes: 0,
            error: state.error.clone(),
        },
    }
}

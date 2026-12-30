//! In-process WireGuard (`kciktv-tunnel`, userspace, no adapter or admin rights) exposed as a SOCKS5 proxy on
//! 127.0.0.1 that the proxy settings use. The `.conf` holds a private key, so it's sealed by the vault.

use crate::account::vault;
use kciktv_tunnel::{Tunnel, TunnelStatus, WireGuardConfig};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;

/// The largest `.conf` read (a real one is well under 1 KB).
const MAX_CONF_BYTES: u64 = 64 * 1024;

#[derive(Default, Serialize, Deserialize)]
struct Stored {
    /// WireGuard is the proxy's kind (instead of a SOCKS5 or HTTP address).
    #[serde(default)]
    selected: bool,
    /// The source file name, for the settings row.
    #[serde(default)]
    name: Option<String>,
    /// The `.conf` text, sealed by the vault.
    #[serde(default)]
    sealed: Option<String>,
}

#[derive(Default)]
struct State {
    selected: bool,
    name: Option<String>,
    /// The `.conf` text once the vault opened it.
    conf: Option<String>,
    /// Read while the vault was locked.
    pending: Option<String>,
    tunnel: Option<Tunnel>,
    /// Why the tunnel didn't start.
    error: Option<String>,
}

static STATE: Mutex<State> = Mutex::new(State {
    selected: false,
    name: None,
    conf: None,
    pending: None,
    tunnel: None,
    error: None,
});

fn path() -> Option<std::path::PathBuf> {
    Some(crate::system::secret::config_dir()?.join("wireguard.json"))
}

/// Reads the saved choice and configuration, before the proxy is applied.
pub fn load() {
    let Some(stored) = path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str::<Stored>(&t).ok())
    else {
        return;
    };
    let mut state = STATE.lock().unwrap();
    state.selected = stored.selected;
    state.name = stored.name;
    if let Some(sealed) = stored.sealed {
        if vault::is_open() {
            state.conf = vault::open_str(vault::purpose::WIREGUARD, &sealed);
        } else {
            state.pending = Some(sealed);
        }
    }
}

/// The vault opened: reads the waiting configuration (the caller reapplies the proxy).
pub fn vault_opened() {
    let mut state = STATE.lock().unwrap();
    if let Some(sealed) = state.pending.take() {
        state.conf = vault::open_str(vault::purpose::WIREGUARD, &sealed);
    }
}

/// The vault was reset: the sealed configuration no longer opens.
pub fn forget() {
    let mut state = STATE.lock().unwrap();
    state.pending = None;
    state.conf = None;
    state.name = None;
    stop_locked(&mut state);
    drop(state);
    save();
}

fn save() {
    let state = STATE.lock().unwrap();
    let sealed = match &state.conf {
        Some(conf) => vault::seal_str(vault::purpose::WIREGUARD, conf),
        None => state.pending.clone(),
    };
    let stored = Stored {
        selected: state.selected,
        name: state.name.clone(),
        sealed,
    };
    drop(state);
    let Some(path) = path() else { return };
    match serde_json::to_string_pretty(&stored) {
        Ok(text) => {
            if let Err(e) = crate::system::secret::write_private(&path, text.as_bytes()) {
                log::warn!("wireguard.json not saved: {e}");
            }
        }
        Err(e) => log::warn!("wireguard.json not saved: {e}"),
    }
}

/// Whether WireGuard is the proxy's kind.
pub fn selected() -> bool {
    STATE.lock().unwrap().selected
}

pub fn set_selected(on: bool) {
    STATE.lock().unwrap().selected = on;
    save();
}

/// The configuration's file name, endpoint and address, when there is one.
pub fn summary() -> Option<(String, String, String)> {
    let state = STATE.lock().unwrap();
    let conf = state.conf.as_deref()?;
    let parsed = WireGuardConfig::parse(conf).ok()?;
    Some((
        state.name.clone().unwrap_or_default(),
        parsed.endpoint().to_string(),
        parsed.address(),
    ))
}

/// The configuration waits for the vault (the app lock).
pub fn locked() -> bool {
    STATE.lock().unwrap().pending.is_some()
}

/// Reads and keeps a `.conf` (sealed); the running tunnel stops and the next [`port`] starts the new one.
pub fn import(path: &std::path::Path) -> Result<(), String> {
    use std::io::Read;
    let mut text = String::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(MAX_CONF_BYTES).read_to_string(&mut text))
        .map_err(|e| e.to_string())?;
    WireGuardConfig::parse(&text).map_err(|e| e.to_string())?;
    let name = path.file_name().map(|n| n.to_string_lossy().to_string());
    {
        let mut state = STATE.lock().unwrap();
        stop_locked(&mut state);
        state.conf = Some(text);
        state.pending = None;
        state.name = name;
        state.error = None;
    }
    save();
    Ok(())
}

/// Drops the configuration and stops the tunnel.
pub fn remove() {
    {
        let mut state = STATE.lock().unwrap();
        stop_locked(&mut state);
        state.conf = None;
        state.pending = None;
        state.name = None;
        state.error = None;
    }
    save();
}

fn stop_locked(state: &mut State) {
    if let Some(tunnel) = state.tunnel.take() {
        tunnel.stop();
    }
}

/// Stops the tunnel (the proxy is off, or another kind is chosen).
pub fn stop() {
    stop_locked(&mut STATE.lock().unwrap());
}

/// The running tunnel's local SOCKS5 port, starting it when needed; `None` without a configuration or on
/// failure (see [`status`]).
pub fn port() -> Option<u16> {
    let mut state = STATE.lock().unwrap();
    if let Some(tunnel) = &state.tunnel {
        return Some(tunnel.socks_port());
    }
    let conf = state.conf.clone()?;
    let started = WireGuardConfig::parse(&conf)
        .map_err(|e| e.to_string())
        .and_then(|c| Tunnel::start(c).map_err(|e| e.to_string()));
    match started {
        Ok(tunnel) => {
            let port = tunnel.socks_port();
            log::info!("wireguard: tunnel up, SOCKS5 on 127.0.0.1:{port}");
            state.tunnel = Some(tunnel);
            state.error = None;
            Some(port)
        }
        Err(e) => {
            log::warn!("wireguard: {e}");
            state.error = Some(e);
            None
        }
    }
}

/// The running tunnel's state, or why it didn't start.
pub enum Status {
    Off,
    Failed(String),
    Running(TunnelStatus),
}

pub fn status() -> Status {
    let state = STATE.lock().unwrap();
    match (&state.tunnel, &state.error) {
        (Some(tunnel), _) => Status::Running(tunnel.status()),
        (None, Some(e)) => Status::Failed(e.clone()),
        (None, None) => Status::Off,
    }
}

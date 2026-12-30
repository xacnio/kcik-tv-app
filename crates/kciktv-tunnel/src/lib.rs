//! App-only WireGuard client: no TUN device, admin rights or system routing changes.
//! [`Tunnel::start`] runs boringtun and smoltcp on one thread behind a SOCKS5 proxy on 127.0.0.1; with
//! `socks5h://` names resolve through the tunnel using the config's DNS servers.

mod config;
mod device;
mod engine;
mod socks;

#[cfg(test)]
mod tests;

use std::io;
use std::net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use boringtun::noise::Tunn;
use boringtun::x25519::{PublicKey, StaticSecret};
use rand_core::{OsRng, RngCore};

pub use config::{ConfigError, InterfaceAddress, WireGuardConfig};

use engine::{Engine, EngineSetup, Shared, Waker};

/// The MTU used when the config sets none (the wg-quick default).
pub const DEFAULT_MTU: u16 = 1420;

/// A snapshot of the tunnel's state.
#[derive(Debug, Clone, Default)]
pub struct TunnelStatus {
    /// A WireGuard session with the server is established.
    pub handshake_done: bool,
    /// Time since the current session's handshake.
    pub since_handshake: Option<Duration>,
    /// Payload bytes received through the tunnel.
    pub rx_bytes: u64,
    /// Payload bytes sent through the tunnel.
    pub tx_bytes: u64,
    /// The last problem seen, cleared when a handshake completes.
    pub last_error: Option<String>,
}

/// Why a tunnel could not start.
#[derive(Debug, thiserror::Error)]
pub enum TunnelError {
    #[error("cannot resolve the WireGuard endpoint `{endpoint}`: {source}")]
    Resolve { endpoint: String, source: io::Error },
    #[error("the WireGuard endpoint `{0}` resolved to no address")]
    NoAddress(String),
    #[error("cannot open a UDP socket for WireGuard: {0}")]
    Udp(io::Error),
    #[error("cannot open the local SOCKS5 proxy: {0}")]
    Socks(io::Error),
    #[error("cannot start a tunnel thread: {0}")]
    Thread(io::Error),
}

/// A running WireGuard tunnel with its local SOCKS5 proxy. Stops when dropped.
pub struct Tunnel {
    shared: Arc<Shared>,
    socks_port: u16,
    threads: Mutex<Vec<JoinHandle<()>>>,
}

/// UDP socket buffer size: a whole TCP window can arrive as one burst of datagrams.
const UDP_BUFFER: usize = 4 * 1024 * 1024;

/// Binds a UDP socket with large send/receive buffers.
pub(crate) fn bind_udp(addr: SocketAddr) -> io::Result<UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let socket = Socket::new(Domain::for_address(addr), Type::DGRAM, Some(Protocol::UDP))?;
    if let Err(e) = socket.set_recv_buffer_size(UDP_BUFFER) {
        log::debug!("tunnel: cannot enlarge the UDP receive buffer: {e}");
    }
    if let Err(e) = socket.set_send_buffer_size(UDP_BUFFER) {
        log::debug!("tunnel: cannot enlarge the UDP send buffer: {e}");
    }
    socket.bind(&addr.into())?;
    Ok(socket.into())
}

fn resolve_endpoint(endpoint: &str) -> Result<SocketAddr, TunnelError> {
    let addrs: Vec<SocketAddr> = endpoint
        .to_socket_addrs()
        .map_err(|source| TunnelError::Resolve {
            endpoint: endpoint.to_string(),
            source,
        })?
        .collect();
    addrs
        .iter()
        .find(|a| a.is_ipv4())
        .or_else(|| addrs.first())
        .copied()
        .ok_or_else(|| TunnelError::NoAddress(endpoint.to_string()))
}

impl Tunnel {
    /// Resolves the endpoint (IPv4 preferred), starts the session and SOCKS5 server, and returns before the handshake.
    pub fn start(config: WireGuardConfig) -> Result<Tunnel, TunnelError> {
        Self::start_with_socks_port(config, 0)
    }

    /// Like [`Tunnel::start`], with a fixed SOCKS5 port (0 = OS-chosen).
    pub fn start_with_socks_port(
        config: WireGuardConfig,
        socks_port: u16,
    ) -> Result<Tunnel, TunnelError> {
        let endpoint = resolve_endpoint(&config.endpoint)?;

        let (udp_bind, loopback): (SocketAddr, SocketAddr) = if endpoint.is_ipv4() {
            (([0, 0, 0, 0], 0).into(), ([127, 0, 0, 1], 0).into())
        } else {
            (
                (std::net::Ipv6Addr::UNSPECIFIED, 0).into(),
                (std::net::Ipv6Addr::LOCALHOST, 0).into(),
            )
        };
        let udp = bind_udp(udp_bind).map_err(TunnelError::Udp)?;
        let udp_port = udp.local_addr().map_err(TunnelError::Udp)?.port();
        let wake_socket = UdpSocket::bind(loopback).map_err(TunnelError::Udp)?;
        let wake_target = SocketAddr::new(loopback.ip(), udp_port);

        let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], socks_port)))
            .map_err(TunnelError::Socks)?;
        let socks_port = listener.local_addr().map_err(TunnelError::Socks)?.port();

        let tunn = Tunn::new(
            StaticSecret::from(config.private_key),
            PublicKey::from(config.peer_public_key),
            config.preshared_key,
            config.persistent_keepalive,
            OsRng.next_u32() >> 8,
            None,
        );

        let (commands_tx, commands_rx) = mpsc::channel();
        let shared = Arc::new(Shared {
            stop: Default::default(),
            status: Mutex::new(TunnelStatus::default()),
            waker: Waker::new(wake_socket, wake_target),
            commands: Mutex::new(commands_tx),
            open_sockets: Default::default(),
        });

        let engine = Engine::new(EngineSetup {
            shared: shared.clone(),
            udp,
            endpoint,
            tunn,
            addresses: config
                .addresses
                .iter()
                .map(|a| (a.addr, a.prefix))
                .collect(),
            dns_servers: config.dns.clone(),
            mtu: config.mtu.unwrap_or(DEFAULT_MTU) as usize,
            commands: commands_rx,
            seed: OsRng.next_u64(),
        });

        let tunnel_thread = thread::Builder::new()
            .name("kciktv-tunnel".into())
            .spawn(move || engine.run())
            .map_err(TunnelError::Thread)?;
        let listener_shared = shared.clone();
        let listener_thread = thread::Builder::new()
            .name("kciktv-socks".into())
            .spawn(move || socks::run_listener(listener, listener_shared));
        let listener_thread = match listener_thread {
            Ok(handle) => handle,
            Err(e) => {
                shared.stop.store(true, Ordering::Release);
                shared.waker.wake();
                let _ = tunnel_thread.join();
                return Err(TunnelError::Thread(e));
            }
        };

        log::info!(
            "tunnel: SOCKS5 proxy on 127.0.0.1:{socks_port} via WireGuard {} ({})",
            config.endpoint,
            endpoint
        );
        Ok(Tunnel {
            shared,
            socks_port,
            threads: Mutex::new(vec![tunnel_thread, listener_thread]),
        })
    }

    /// The local SOCKS5 port on 127.0.0.1.
    pub fn socks_port(&self) -> u16 {
        self.socks_port
    }

    /// A snapshot of the tunnel's state.
    pub fn status(&self) -> TunnelStatus {
        self.shared
            .status
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default()
    }

    /// The number of TCP connections the tunnel currently holds open.
    pub fn open_connections(&self) -> usize {
        self.shared.open_sockets.load(Ordering::Relaxed)
    }

    /// Whether [`Tunnel::stop`] was called.
    pub fn is_stopped(&self) -> bool {
        self.shared.stopped()
    }

    /// Stops everything (threads end, sockets close). Drop does the same.
    pub fn stop(&self) {
        if !self.shared.stop.swap(true, Ordering::AcqRel) {
            log::info!("tunnel: stop requested");
        }
        self.shared.waker.wake();
        // Unblock the listener's accept().
        let _ = TcpStream::connect_timeout(
            &SocketAddr::from(([127, 0, 0, 1], self.socks_port)),
            Duration::from_millis(500),
        );
        let handles: Vec<JoinHandle<()>> = match self.threads.lock() {
            Ok(mut threads) => threads.drain(..).collect(),
            Err(_) => Vec::new(),
        };
        let current = thread::current().id();
        for handle in handles {
            if handle.thread().id() != current {
                let _ = handle.join();
            }
        }
    }
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        self.stop();
    }
}

impl std::fmt::Debug for Tunnel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tunnel")
            .field("socks_port", &self.socks_port)
            .field("stopped", &self.is_stopped())
            .finish()
    }
}

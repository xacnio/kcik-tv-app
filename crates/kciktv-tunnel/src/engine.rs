//! The tunnel thread: owns the WireGuard session (`Tunn`), the smoltcp interface and sockets and the UDP socket.

use std::collections::{HashMap, HashSet};
use std::io;
use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use boringtun::noise::errors::WireGuardError;
use boringtun::noise::{Tunn, TunnResult};
use smoltcp::iface::{Config as IfaceConfig, Interface, SocketHandle, SocketSet};
use smoltcp::socket::dns::{self, GetQueryResultError, QueryHandle};
use smoltcp::socket::tcp;
use smoltcp::time::{Duration as SmolDuration, Instant as SmolInstant};
use smoltcp::wire::{DnsQueryType, HardwareAddress, IpAddress, IpCidr};

use crate::TunnelStatus;
use crate::device::QueueDevice;

/// Scratch buffer size for UDP datagrams and boringtun output (any IP packet + WireGuard overhead fits).
const SCRATCH: usize = 65_535 + 256;
const TCP_RX_BUFFER: usize = 512 * 1024;
const TCP_TX_BUFFER: usize = 256 * 1024;
/// The largest chunk handed to a client writer in one message.
const CHUNK: usize = 32 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const TIMER_INTERVAL: Duration = Duration::from_millis(100);
const DNS_CACHE_TTL: Duration = Duration::from_secs(60);
const HANDSHAKE_RETRY: Duration = Duration::from_secs(20);
/// How long a connection both sides have finished may wait for the remote's last ACK before it is aborted.
const LINGER: Duration = Duration::from_secs(30);
/// After the client closed its side, how long the remote may stay silent before the connection is aborted.
const HALF_CLOSED_IDLE: Duration = Duration::from_secs(120);
const MAX_WAIT: Duration = Duration::from_millis(50);
const MIN_WAIT: Duration = Duration::from_millis(1);

/// Wakes the tunnel thread by sending an empty datagram to its UDP socket over loopback.
pub(crate) struct Waker {
    socket: UdpSocket,
    target: SocketAddr,
    pending: AtomicBool,
}

impl Waker {
    pub(crate) fn new(socket: UdpSocket, target: SocketAddr) -> Self {
        Waker {
            socket,
            target,
            pending: AtomicBool::new(false),
        }
    }

    /// Asks the tunnel thread to run a cycle soon. Wakes are coalesced until the thread runs.
    pub(crate) fn wake(&self) {
        if !self.pending.swap(true, Ordering::AcqRel) {
            let _ = self.socket.send_to(&[], self.target);
        }
    }

    fn clear(&self) {
        self.pending.store(false, Ordering::Release);
    }
}

/// State shared by the tunnel thread, the SOCKS threads and the `Tunnel` handle.
pub(crate) struct Shared {
    pub(crate) stop: AtomicBool,
    pub(crate) status: Mutex<TunnelStatus>,
    pub(crate) waker: Waker,
    pub(crate) commands: Mutex<mpsc::Sender<Command>>,
    /// TCP sockets currently in the smoltcp socket set.
    pub(crate) open_sockets: AtomicUsize,
}

impl Shared {
    pub(crate) fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    pub(crate) fn send_command(&self, command: Command) -> bool {
        let sent = match self.commands.lock() {
            Ok(tx) => tx.send(command).is_ok(),
            Err(_) => false,
        };
        if sent {
            self.waker.wake();
        }
        sent
    }

    fn set_error(&self, message: impl Into<String>) {
        if let Ok(mut status) = self.status.lock() {
            status.last_error = Some(message.into());
        }
    }
}

pub(crate) enum Target {
    Ip(SocketAddr),
    Domain(String, u16),
}

/// Why a CONNECT failed; maps to a SOCKS5 reply code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConnectFailure {
    General,
    HostUnreachable,
    Refused,
    AddressTypeNotSupported,
}

/// Data for the client, from the remote side.
pub(crate) enum ToClient {
    Data(Vec<u8>),
    /// The remote closed its sending half (FIN).
    Eof,
    /// The connection was reset or aborted.
    Reset,
}

/// Data from the client, for the remote side.
pub(crate) enum FromClient {
    Data(Vec<u8>),
    /// The client closed its sending half.
    Eof,
}

pub(crate) struct ConnectRequest {
    pub(crate) target: Target,
    pub(crate) reply: SyncSender<Result<SocketAddr, ConnectFailure>>,
    pub(crate) to_client: SyncSender<ToClient>,
    pub(crate) from_client: Receiver<FromClient>,
}

pub(crate) enum Command {
    Connect(ConnectRequest),
}

enum Phase {
    Resolving {
        query: QueryHandle,
        qtype: DnsQueryType,
        name: String,
        port: u16,
        tried_other: bool,
    },
    Connecting,
    Open,
}

struct Conn {
    phase: Phase,
    socket: Option<SocketHandle>,
    local_port: u16,
    deadline: Instant,
    reply: Option<SyncSender<Result<SocketAddr, ConnectFailure>>>,
    to_client: SyncSender<ToClient>,
    from_client: Receiver<FromClient>,
    pending_out: Option<ToClient>,
    pending_in: Option<(Vec<u8>, usize)>,
    client_eof: bool,
    final_queued: bool,
    final_delivered: bool,
    writer_gone: bool,
    /// Set once the connection can be dropped (after the next poll sends any RST).
    finished: bool,
    finished_both_at: Option<Instant>,
    last_rx: Instant,
}

impl Conn {
    fn fail(&mut self, failure: ConnectFailure) {
        if let Some(reply) = self.reply.take() {
            let _ = reply.send(Err(failure));
        }
        self.finished = true;
    }
}

pub(crate) struct EngineSetup {
    pub(crate) shared: Arc<Shared>,
    pub(crate) udp: UdpSocket,
    pub(crate) endpoint: SocketAddr,
    pub(crate) tunn: Tunn,
    pub(crate) addresses: Vec<(IpAddr, u8)>,
    pub(crate) dns_servers: Vec<IpAddr>,
    pub(crate) mtu: usize,
    pub(crate) commands: Receiver<Command>,
    pub(crate) seed: u64,
}

pub(crate) struct Engine {
    shared: Arc<Shared>,
    udp: UdpSocket,
    endpoint: SocketAddr,
    tunn: Tunn,
    iface: Interface,
    device: QueueDevice,
    sockets: SocketSet<'static>,
    dns: SocketHandle,
    dns_cache: HashMap<String, (IpAddr, Instant)>,
    conns: Vec<Conn>,
    commands: Receiver<Command>,
    has_v4: bool,
    has_v6: bool,
    next_port: u16,
    used_ports: HashSet<u16>,
    out: Vec<u8>,
    next_timers: Instant,
    last_handshake_retry: Instant,
    expired_reported: bool,
    current_timeout: Option<Duration>,
}

fn smol_now() -> SmolInstant {
    SmolInstant::now()
}

fn send_udp(udp: &UdpSocket, endpoint: SocketAddr, packet: &[u8], shared: &Shared) {
    if let Err(e) = udp.send_to(packet, endpoint) {
        log::debug!("tunnel: sending to {endpoint} failed: {e}");
        if e.kind() != io::ErrorKind::WouldBlock {
            shared.set_error(format!("cannot reach the WireGuard server: {e}"));
        }
    }
}

impl Engine {
    pub(crate) fn new(setup: EngineSetup) -> Engine {
        let EngineSetup {
            shared,
            udp,
            endpoint,
            tunn,
            addresses,
            dns_servers,
            mtu,
            commands,
            seed,
        } = setup;

        let mut device = QueueDevice::new(mtu);
        let mut config = IfaceConfig::new(HardwareAddress::Ip);
        config.random_seed = seed;
        let mut iface = Interface::new(config, &mut device, smol_now());

        let v4 = addresses.iter().find(|(a, _)| a.is_ipv4()).copied();
        let v6 = addresses.iter().find(|(a, _)| a.is_ipv6()).copied();
        iface.update_ip_addrs(|addrs| {
            for (addr, prefix) in v4.iter().chain(v6.iter()) {
                let _ = addrs.push(IpCidr::new(IpAddress::from(*addr), *prefix));
            }
        });
        // Medium::Ip has no link layer: the gateway is never looked up, so the interface's own address works as
        // the next hop of a default route that sends every destination into the tunnel.
        if let Some((IpAddr::V4(a), _)) = v4 {
            let _ = iface.routes_mut().add_default_ipv4_route(a);
        }
        if let Some((IpAddr::V6(a), _)) = v6 {
            let _ = iface.routes_mut().add_default_ipv6_route(a);
        }

        let has_v4 = v4.is_some();
        let has_v6 = v6.is_some();
        let mut servers: Vec<IpAddress> = dns_servers
            .iter()
            .filter(|ip| (ip.is_ipv4() && has_v4) || (ip.is_ipv6() && has_v6))
            .map(|ip| IpAddress::from(*ip))
            .collect();
        if servers.is_empty() {
            servers.push(if has_v4 {
                IpAddress::v4(1, 1, 1, 1)
            } else {
                IpAddress::v6(0x2606, 0x4700, 0x4700, 0, 0, 0, 0, 0x1111)
            });
        }
        let mut sockets = SocketSet::new(Vec::new());
        let dns = sockets.add(dns::Socket::new(&servers, Vec::new()));

        let now = Instant::now();
        Engine {
            shared,
            udp,
            endpoint,
            tunn,
            iface,
            device,
            sockets,
            dns,
            dns_cache: HashMap::new(),
            conns: Vec::new(),
            commands,
            has_v4,
            has_v6,
            next_port: 49152 + (seed % 16000) as u16,
            used_ports: HashSet::new(),
            out: vec![0u8; SCRATCH],
            next_timers: now,
            last_handshake_retry: now,
            expired_reported: false,
            current_timeout: None,
        }
    }

    pub(crate) fn run(mut self) {
        log::info!("tunnel: starting, WireGuard endpoint {}", self.endpoint);
        self.initiate_handshake();
        let mut rbuf = vec![0u8; SCRATCH];
        while !self.shared.stopped() {
            self.receive(&mut rbuf);
            if self.shared.stopped() {
                break;
            }
            // Clear before draining the channels: a wake that races with this cycle sends a fresh datagram.
            self.shared.waker.clear();
            self.iface
                .poll(smol_now(), &mut self.device, &mut self.sockets);
            self.service_commands();
            self.service_conns();
            self.iface
                .poll(smol_now(), &mut self.device, &mut self.sockets);
            self.flush_tx();
            self.reap();
            self.timers();
        }
        self.shutdown();
    }

    fn shutdown(&mut self) {
        log::info!("tunnel: stopping ({} open connections)", self.conns.len());
        for conn in &mut self.conns {
            if let Some(handle) = conn.socket {
                self.sockets.get_mut::<tcp::Socket>(handle).abort();
            }
            conn.fail(ConnectFailure::General);
            let _ = conn.to_client.try_send(ToClient::Reset);
        }
        // Let the RSTs out so the server forgets the connections.
        self.iface
            .poll(smol_now(), &mut self.device, &mut self.sockets);
        self.flush_tx();
        self.conns.clear();
    }

    fn initiate_handshake(&mut self) {
        self.last_handshake_retry = Instant::now();
        if let TunnResult::WriteToNetwork(packet) =
            self.tunn.format_handshake_initiation(&mut self.out, false)
        {
            send_udp(&self.udp, self.endpoint, packet, &self.shared);
        }
    }

    fn wait_time(&mut self) -> Duration {
        let delay = self
            .iface
            .poll_delay(smol_now(), &self.sockets)
            .map(|d| Duration::from_micros(d.total_micros()))
            .unwrap_or(MAX_WAIT);
        let until_timers = self.next_timers.saturating_duration_since(Instant::now());
        delay.min(until_timers).clamp(MIN_WAIT, MAX_WAIT)
    }

    fn receive(&mut self, rbuf: &mut [u8]) {
        let wait = self.wait_time();
        if self.current_timeout != Some(wait) && self.udp.set_read_timeout(Some(wait)).is_ok() {
            self.current_timeout = Some(wait);
        }
        match self.udp.recv_from(rbuf) {
            Ok((n, src)) => self.on_datagram(&rbuf[..n], src),
            Err(e) => {
                match e.kind() {
                    io::ErrorKind::WouldBlock
                    | io::ErrorKind::TimedOut
                    | io::ErrorKind::Interrupted => {}
                    // Windows reports an ICMP port unreachable from an earlier send this way.
                    io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionRefused => {}
                    _ => {
                        log::warn!("tunnel: UDP receive failed: {e}");
                        std::thread::sleep(Duration::from_millis(10));
                    }
                }
                return;
            }
        }
        // Drain whatever else already arrived, without blocking.
        if self.udp.set_nonblocking(true).is_err() {
            return;
        }
        for _ in 0..2048 {
            match self.udp.recv_from(rbuf) {
                Ok((n, src)) => self.on_datagram(&rbuf[..n], src),
                Err(e) if e.kind() == io::ErrorKind::ConnectionReset => continue,
                Err(_) => break,
            }
        }
        let _ = self.udp.set_nonblocking(false);
    }

    fn on_datagram(&mut self, data: &[u8], src: SocketAddr) {
        if data.is_empty() || src != self.endpoint {
            return;
        }
        match self.tunn.decapsulate(Some(src.ip()), data, &mut self.out) {
            TunnResult::WriteToNetwork(packet) => {
                send_udp(&self.udp, self.endpoint, packet, &self.shared);
                // Flush packets boringtun queued while the handshake was pending.
                while let TunnResult::WriteToNetwork(packet) =
                    self.tunn.decapsulate(None, &[], &mut self.out)
                {
                    send_udp(&self.udp, self.endpoint, packet, &self.shared);
                }
            }
            TunnResult::WriteToTunnelV4(packet, _) | TunnResult::WriteToTunnelV6(packet, _) => {
                self.device.push_rx(packet.to_vec());
            }
            TunnResult::Err(e) => log::debug!("tunnel: dropped a datagram: {e:?}"),
            TunnResult::Done => {}
        }
    }

    fn flush_tx(&mut self) {
        while let Some(packet) = self.device.pop_tx() {
            match self.tunn.encapsulate(&packet, &mut self.out) {
                TunnResult::WriteToNetwork(data) => {
                    send_udp(&self.udp, self.endpoint, data, &self.shared)
                }
                TunnResult::Err(e) => log::debug!("tunnel: encapsulate failed: {e:?}"),
                _ => {}
            }
        }
    }

    fn timers(&mut self) {
        let now = Instant::now();
        if now < self.next_timers {
            return;
        }
        self.next_timers = now + TIMER_INTERVAL;
        match self.tunn.update_timers(&mut self.out) {
            TunnResult::WriteToNetwork(packet) => {
                send_udp(&self.udp, self.endpoint, packet, &self.shared)
            }
            TunnResult::Err(WireGuardError::ConnectionExpired) => {
                if !self.expired_reported {
                    self.expired_reported = true;
                    log::warn!(
                        "tunnel: no WireGuard session with {} (handshake timed out or expired)",
                        self.endpoint
                    );
                    self.shared.set_error(
                        "the WireGuard handshake did not complete (no answer from the server)",
                    );
                }
                if now.duration_since(self.last_handshake_retry) >= HANDSHAKE_RETRY {
                    self.initiate_handshake();
                }
            }
            TunnResult::Err(e) => log::debug!("tunnel: timers: {e:?}"),
            _ => {}
        }

        let (since, tx, rx, _, _) = self.tunn.stats();
        if since.is_some() && self.expired_reported {
            self.expired_reported = false;
        }
        if let Ok(mut status) = self.shared.status.lock() {
            if since.is_some() && !status.handshake_done {
                log::info!("tunnel: WireGuard handshake with {} done", self.endpoint);
                status.last_error = None;
            }
            status.handshake_done = since.is_some();
            status.since_handshake = since;
            status.tx_bytes = tx as u64;
            status.rx_bytes = rx as u64;
        }
    }

    fn service_commands(&mut self) {
        while let Ok(Command::Connect(request)) = self.commands.try_recv() {
            self.start_conn(request);
        }
    }

    fn start_conn(&mut self, request: ConnectRequest) {
        let mut conn = Conn {
            phase: Phase::Connecting,
            socket: None,
            local_port: 0,
            deadline: Instant::now() + CONNECT_TIMEOUT,
            reply: Some(request.reply),
            to_client: request.to_client,
            from_client: request.from_client,
            pending_out: None,
            pending_in: None,
            client_eof: false,
            final_queued: false,
            final_delivered: false,
            writer_gone: false,
            finished: false,
            finished_both_at: None,
            last_rx: Instant::now(),
        };
        match request.target {
            Target::Ip(addr) => self.open_tcp(&mut conn, addr),
            Target::Domain(name, port) => {
                if let Ok(ip) = name
                    .trim_start_matches('[')
                    .trim_end_matches(']')
                    .parse::<IpAddr>()
                {
                    self.open_tcp(&mut conn, SocketAddr::new(ip, port));
                } else {
                    let key = name.trim_end_matches('.').to_ascii_lowercase();
                    let cached = self
                        .dns_cache
                        .get(&key)
                        .filter(|(_, expires)| *expires > Instant::now())
                        .map(|(ip, _)| *ip);
                    match cached {
                        Some(ip) => {
                            log::debug!("tunnel: {key} -> {ip} (cached)");
                            self.open_tcp(&mut conn, SocketAddr::new(ip, port));
                        }
                        None => {
                            let qtype = if self.has_v4 {
                                DnsQueryType::A
                            } else {
                                DnsQueryType::Aaaa
                            };
                            match self.start_query(&key, qtype) {
                                Some(query) => {
                                    conn.phase = Phase::Resolving {
                                        query,
                                        qtype,
                                        name: key,
                                        port,
                                        tried_other: false,
                                    }
                                }
                                None => conn.fail(ConnectFailure::HostUnreachable),
                            }
                        }
                    }
                }
            }
        }
        if !conn.finished || conn.socket.is_some() {
            self.conns.push(conn);
        }
    }

    fn start_query(&mut self, name: &str, qtype: DnsQueryType) -> Option<QueryHandle> {
        let socket = self.sockets.get_mut::<dns::Socket>(self.dns);
        match socket.start_query(self.iface.context(), name, qtype) {
            Ok(handle) => Some(handle),
            Err(e) => {
                log::debug!("tunnel: DNS query for {name} not started: {e}");
                None
            }
        }
    }

    fn supports(&self, ip: &IpAddr) -> bool {
        match ip {
            IpAddr::V4(_) => self.has_v4,
            IpAddr::V6(_) => self.has_v6,
        }
    }

    fn allocate_port(&mut self) -> Option<u16> {
        for _ in 0..16384 {
            let port = self.next_port;
            self.next_port = if self.next_port == u16::MAX {
                49152
            } else {
                self.next_port + 1
            };
            if self.used_ports.insert(port) {
                return Some(port);
            }
        }
        None
    }

    fn open_tcp(&mut self, conn: &mut Conn, addr: SocketAddr) {
        if !self.supports(&addr.ip()) {
            conn.fail(ConnectFailure::AddressTypeNotSupported);
            return;
        }
        if addr.ip().is_unspecified() || addr.port() == 0 {
            conn.fail(ConnectFailure::HostUnreachable);
            return;
        }
        let Some(local_port) = self.allocate_port() else {
            conn.fail(ConnectFailure::General);
            return;
        };
        let mut socket = tcp::Socket::new(
            tcp::SocketBuffer::new(vec![0u8; TCP_RX_BUFFER]),
            tcp::SocketBuffer::new(vec![0u8; TCP_TX_BUFFER]),
        );
        socket.set_nagle_enabled(false);
        // Without congestion control smoltcp sends a whole window at once, which real paths drop.
        socket.set_congestion_control(tcp::CongestionControl::Cubic);
        socket.set_keep_alive(Some(SmolDuration::from_secs(25)));
        socket.set_timeout(Some(SmolDuration::from_secs(90)));
        if let Err(e) = socket.connect(self.iface.context(), addr, local_port) {
            log::debug!("tunnel: connect to {addr} failed: {e}");
            self.used_ports.remove(&local_port);
            conn.fail(ConnectFailure::General);
            return;
        }
        log::debug!("tunnel: connecting to {addr} from port {local_port}");
        conn.socket = Some(self.sockets.add(socket));
        conn.local_port = local_port;
        conn.phase = Phase::Connecting;
    }

    fn service_conns(&mut self) {
        let mut conns = std::mem::take(&mut self.conns);
        for conn in &mut conns {
            if conn.finished {
                continue;
            }
            match conn.phase {
                Phase::Resolving { .. } => self.service_resolving(conn),
                Phase::Connecting => self.service_connecting(conn),
                Phase::Open => self.service_open(conn),
            }
        }
        // Commands started while servicing (none today) would land in self.conns.
        conns.append(&mut self.conns);
        self.conns = conns;
    }

    fn service_resolving(&mut self, conn: &mut Conn) {
        let Phase::Resolving {
            query,
            qtype,
            ref name,
            port,
            tried_other,
        } = conn.phase
        else {
            return;
        };
        let name = name.clone();
        let socket = self.sockets.get_mut::<dns::Socket>(self.dns);
        let result = socket.get_query_result(query);
        let addresses: Vec<IpAddr> = match result {
            Err(GetQueryResultError::Pending) => {
                if Instant::now() >= conn.deadline {
                    socket.cancel_query(query);
                    log::debug!("tunnel: DNS lookup for {name} timed out");
                    conn.fail(ConnectFailure::HostUnreachable);
                }
                return;
            }
            Err(GetQueryResultError::Failed) => Vec::new(),
            Ok(list) => list.iter().map(|a| IpAddr::from(*a)).collect(),
        };
        if let Some(ip) = addresses.iter().copied().find(|ip| self.supports(ip)) {
            log::debug!("tunnel: {name} -> {ip}");
            self.dns_cache
                .retain(|_, (_, expires)| *expires > Instant::now());
            self.dns_cache
                .insert(name, (ip, Instant::now() + DNS_CACHE_TTL));
            self.open_tcp(conn, SocketAddr::new(ip, port));
            return;
        }
        // Try the other record type when the interface has both address families.
        if !tried_other && self.has_v4 && self.has_v6 {
            let other = if qtype == DnsQueryType::A {
                DnsQueryType::Aaaa
            } else {
                DnsQueryType::A
            };
            if let Some(query) = self.start_query(&name, other) {
                conn.phase = Phase::Resolving {
                    query,
                    qtype: other,
                    name,
                    port,
                    tried_other: true,
                };
                return;
            }
        }
        log::debug!("tunnel: cannot resolve {name}");
        conn.fail(ConnectFailure::HostUnreachable);
    }

    fn service_connecting(&mut self, conn: &mut Conn) {
        let Some(handle) = conn.socket else {
            conn.fail(ConnectFailure::General);
            return;
        };
        let socket = self.sockets.get_mut::<tcp::Socket>(handle);
        match socket.state() {
            tcp::State::Established | tcp::State::CloseWait => {
                let bound = socket
                    .local_endpoint()
                    .map(|ep| SocketAddr::new(IpAddr::from(ep.addr), ep.port))
                    .unwrap_or_else(|| SocketAddr::from(([0, 0, 0, 0], 0)));
                let delivered = conn
                    .reply
                    .take()
                    .is_some_and(|reply| reply.send(Ok(bound)).is_ok());
                if delivered {
                    conn.phase = Phase::Open;
                    self.service_open(conn);
                } else {
                    // The SOCKS thread gave up waiting.
                    socket.abort();
                    conn.finished = true;
                }
            }
            tcp::State::Closed => {
                log::debug!("tunnel: connection refused (port {})", conn.local_port);
                conn.fail(ConnectFailure::Refused);
            }
            _ => {
                if Instant::now() >= conn.deadline {
                    socket.abort();
                    log::debug!("tunnel: connect timed out");
                    conn.fail(ConnectFailure::HostUnreachable);
                }
            }
        }
    }

    fn service_open(&mut self, conn: &mut Conn) {
        let Some(handle) = conn.socket else {
            conn.finished = true;
            return;
        };
        let socket = self.sockets.get_mut::<tcp::Socket>(handle);

        // Client -> remote, only as far as the socket's send buffer has room.
        while !conn.client_eof && socket.can_send() {
            if let Some((data, offset)) = conn.pending_in.as_mut() {
                match socket.send_slice(&data[*offset..]) {
                    Ok(n) => {
                        *offset += n;
                        if *offset < data.len() {
                            break;
                        }
                        conn.pending_in = None;
                    }
                    Err(_) => break,
                }
                continue;
            }
            match conn.from_client.try_recv() {
                Ok(FromClient::Data(data)) => conn.pending_in = Some((data, 0)),
                Ok(FromClient::Eof) => {
                    conn.client_eof = true;
                    socket.close();
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    // The client reader failed: give up on the whole connection.
                    socket.abort();
                    conn.client_eof = true;
                    conn.writer_gone = true;
                    conn.finished = true;
                    return;
                }
            }
        }

        // Remote -> client, stopping when the client channel is full so the TCP window closes.
        loop {
            if let Some(message) = conn.pending_out.take() {
                let is_final = !matches!(message, ToClient::Data(_));
                match conn.to_client.try_send(message) {
                    Ok(()) => {
                        if is_final {
                            conn.final_delivered = true;
                        }
                    }
                    Err(TrySendError::Full(message)) => {
                        conn.pending_out = Some(message);
                        break;
                    }
                    Err(TrySendError::Disconnected(_)) => {
                        conn.writer_gone = true;
                        if !conn.final_delivered {
                            socket.abort();
                        }
                        break;
                    }
                }
            }
            if conn.final_queued {
                break;
            }
            if socket.can_recv() {
                let chunk = socket.recv(|buf| {
                    let n = buf.len().min(CHUNK);
                    (n, buf[..n].to_vec())
                });
                match chunk {
                    Ok(chunk) if !chunk.is_empty() => {
                        conn.last_rx = Instant::now();
                        conn.pending_out = Some(ToClient::Data(chunk));
                    }
                    _ => break,
                }
                continue;
            }
            if !socket.may_recv() {
                let reset = socket.state() == tcp::State::Closed && !conn.client_eof;
                conn.pending_out = Some(if reset {
                    ToClient::Reset
                } else {
                    ToClient::Eof
                });
                conn.final_queued = true;
                continue;
            }
            break;
        }

        let state = socket.state();
        if conn.writer_gone && !conn.final_delivered {
            // The client can't receive anymore (the socket was aborted above); the reader ends on its own once
            // the writer flags the close.
            conn.finished = true;
        } else if conn.final_delivered && matches!(state, tcp::State::Closed | tcp::State::TimeWait)
        {
            conn.finished = true;
        } else if conn.client_eof
            && !conn.final_queued
            && conn.last_rx.elapsed() >= HALF_CLOSED_IDLE
        {
            // The client is gone and the remote neither talks nor closes.
            socket.abort();
            conn.finished = true;
        } else if conn.final_delivered && conn.client_eof {
            // Both directions are finished on our side; don't wait forever for the remote's last ACK.
            let since = *conn.finished_both_at.get_or_insert_with(Instant::now);
            if since.elapsed() >= LINGER {
                socket.abort();
                conn.finished = true;
            }
        }
    }

    /// Drops finished connections and their sockets (after the poll that sent any final RST).
    fn reap(&mut self) {
        self.reap_finished();
        // Every socket but the DNS one is a connection's TCP socket.
        let tcp_sockets = self.sockets.iter().count().saturating_sub(1);
        self.shared
            .open_sockets
            .store(tcp_sockets, Ordering::Relaxed);
    }

    fn reap_finished(&mut self) {
        let mut index = 0;
        while index < self.conns.len() {
            if self.conns[index].finished {
                let conn = self.conns.swap_remove(index);
                if let Some(handle) = conn.socket {
                    self.sockets.remove(handle);
                    self.used_ports.remove(&conn.local_port);
                }
                if !conn.final_delivered && !conn.writer_gone {
                    let _ = conn.to_client.try_send(ToClient::Reset);
                }
            } else {
                index += 1;
            }
        }
    }
}

//! End-to-end test against an in-process fake WireGuard server with its own smoltcp stack.

use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use boringtun::noise::{Tunn, TunnResult};
use boringtun::x25519::{PublicKey, StaticSecret};
use rand_core::OsRng;
use smoltcp::iface::{Config as IfaceConfig, Interface, SocketHandle, SocketSet};
use smoltcp::socket::{tcp, udp};
use smoltcp::time::Instant as SmolInstant;
use smoltcp::wire::{HardwareAddress, IpAddress, IpCidr};

use crate::device::QueueDevice;
use crate::{Tunnel, WireGuardConfig};

const SERVER_IP: [u8; 4] = [10, 0, 0, 1];
/// Each smoltcp listening socket takes one connection, so this is the fake server's accept backlog.
const LISTENERS: usize = 16;

/// Prints log records to stderr when `KCIKTV_TUNNEL_TEST_LOG` is set (debug level).
struct StderrLogger;

impl log::Log for StderrLogger {
    fn enabled(&self, _: &log::Metadata<'_>) -> bool {
        true
    }
    fn log(&self, record: &log::Record<'_>) {
        eprintln!(
            "[{:?}] {} {}",
            thread::current().name(),
            record.level(),
            record.args()
        );
    }
    fn flush(&self) {}
}

fn init_log() {
    if std::env::var_os("KCIKTV_TUNNEL_TEST_LOG").is_some()
        && log::set_logger(&StderrLogger).is_ok()
    {
        log::set_max_level(log::LevelFilter::Debug);
    }
}

/// A WireGuard responder with a TCP echo server on 10.0.0.1:80 and a DNS server on 10.0.0.1:53.
struct FakeServer {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for FakeServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn new_listener() -> tcp::Socket<'static> {
    let mut s = tcp::Socket::new(
        tcp::SocketBuffer::new(vec![0u8; 256 * 1024]),
        tcp::SocketBuffer::new(vec![0u8; 256 * 1024]),
    );
    s.listen(80).unwrap();
    s
}

/// Answers `example.test` A queries with 10.0.0.1, everything else with NXDOMAIN.
fn dns_answer(query: &[u8]) -> Option<Vec<u8>> {
    if query.len() < 12 {
        return None;
    }
    // Parse the question name.
    let mut pos = 12;
    let mut labels = Vec::new();
    loop {
        let len = *query.get(pos)? as usize;
        pos += 1;
        if len == 0 {
            break;
        }
        labels.push(String::from_utf8_lossy(query.get(pos..pos + len)?).to_ascii_lowercase());
        pos += len;
    }
    let qtype = u16::from_be_bytes([*query.get(pos)?, *query.get(pos + 1)?]);
    let question_end = pos + 4;
    let name = labels.join(".");
    let found = name == "example.test" && qtype == 1;

    let mut out = Vec::new();
    out.extend_from_slice(&query[0..2]); // id
    out.extend_from_slice(&if found || name == "example.test" {
        [0x81, 0x80]
    } else {
        [0x81, 0x83]
    });
    out.extend_from_slice(&[0, 1, 0, u8::from(found), 0, 0, 0, 0]);
    out.extend_from_slice(query.get(12..question_end)?);
    if found {
        out.extend_from_slice(&[0xC0, 0x0C, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4]);
        out.extend_from_slice(&SERVER_IP);
    }
    Some(out)
}

fn start_server(server_secret: StaticSecret, client_public: PublicKey) -> FakeServer {
    let udp_sock = crate::bind_udp(SocketAddr::from(([127, 0, 0, 1], 0))).unwrap();
    let addr = udp_sock.local_addr().unwrap();
    udp_sock
        .set_read_timeout(Some(Duration::from_millis(2)))
        .unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let stop2 = stop.clone();

    let thread = thread::spawn(move || {
        let mut tunn = Tunn::new(server_secret, client_public, None, None, 7, None);
        let mut device = QueueDevice::new(1420);
        let mut iface = Interface::new(
            IfaceConfig::new(HardwareAddress::Ip),
            &mut device,
            SmolInstant::now(),
        );
        iface.update_ip_addrs(|a| {
            a.push(IpCidr::new(IpAddress::v4(10, 0, 0, 1), 24)).unwrap();
        });
        iface
            .routes_mut()
            .add_default_ipv4_route(SERVER_IP.into())
            .unwrap();

        let mut sockets = SocketSet::new(Vec::new());
        let mut tcp_handles: Vec<SocketHandle> = (0..LISTENERS)
            .map(|_| sockets.add(new_listener()))
            .collect();
        let mut dns_sock = udp::Socket::new(
            udp::PacketBuffer::new(vec![udp::PacketMetadata::EMPTY; 16], vec![0u8; 8192]),
            udp::PacketBuffer::new(vec![udp::PacketMetadata::EMPTY; 16], vec![0u8; 8192]),
        );
        dns_sock.bind(53).unwrap();
        let dns_handle = sockets.add(dns_sock);

        let mut rbuf = vec![0u8; 65_535];
        let mut out = vec![0u8; 65_535 + 256];
        let mut peer: Option<SocketAddr> = None;
        let mut next_timers = Instant::now();
        let mut tmp = vec![0u8; 64 * 1024];

        while !stop2.load(Ordering::Acquire) {
            // Network in.
            let mut first = true;
            loop {
                if !first {
                    udp_sock.set_nonblocking(true).unwrap();
                }
                let got = udp_sock.recv_from(&mut rbuf);
                if !first {
                    udp_sock.set_nonblocking(false).unwrap();
                }
                first = false;
                let Ok((n, src)) = got else { break };
                if n == 0 {
                    continue;
                }
                peer = Some(src);
                match tunn.decapsulate(Some(src.ip()), &rbuf[..n], &mut out) {
                    TunnResult::WriteToNetwork(p) => {
                        udp_sock.send_to(p, src).unwrap();
                        while let TunnResult::WriteToNetwork(p) =
                            tunn.decapsulate(None, &[], &mut out)
                        {
                            udp_sock.send_to(p, src).unwrap();
                        }
                    }
                    TunnResult::WriteToTunnelV4(p, _) | TunnResult::WriteToTunnelV6(p, _) => {
                        device.push_rx(p.to_vec())
                    }
                    _ => {}
                }
            }

            iface.poll(SmolInstant::now(), &mut device, &mut sockets);

            // DNS.
            {
                let s = sockets.get_mut::<udp::Socket>(dns_handle);
                while let Ok((n, meta)) = s.recv_slice(&mut tmp) {
                    if let Some(answer) = dns_answer(&tmp[..n]) {
                        let _ = s.send_slice(&answer, meta.endpoint);
                    }
                }
            }

            // TCP echo with backpressure.
            let mut listening = 0;
            let mut index = 0;
            while index < tcp_handles.len() {
                let h = tcp_handles[index];
                let s = sockets.get_mut::<tcp::Socket>(h);
                if s.state() == tcp::State::Listen {
                    listening += 1;
                }
                while s.can_recv() && s.can_send() {
                    let room = (s.send_capacity() - s.send_queue()).min(tmp.len());
                    let n = s.recv_slice(&mut tmp[..room]).unwrap();
                    if n == 0 {
                        break;
                    }
                    assert_eq!(s.send_slice(&tmp[..n]).unwrap(), n);
                }
                if s.state() == tcp::State::CloseWait && !s.can_recv() {
                    s.close();
                }
                if matches!(s.state(), tcp::State::Closed | tcp::State::TimeWait) {
                    sockets.remove(h);
                    tcp_handles.swap_remove(index);
                    continue;
                }
                index += 1;
            }
            while listening < LISTENERS {
                tcp_handles.push(sockets.add(new_listener()));
                listening += 1;
            }

            iface.poll(SmolInstant::now(), &mut device, &mut sockets);

            // Network out.
            while let Some(p) = device.pop_tx() {
                if let (TunnResult::WriteToNetwork(d), Some(peer)) =
                    (tunn.encapsulate(&p, &mut out), peer)
                {
                    udp_sock.send_to(d, peer).unwrap();
                }
            }
            if Instant::now() >= next_timers {
                next_timers = Instant::now() + Duration::from_millis(100);
                if let (TunnResult::WriteToNetwork(d), Some(peer)) =
                    (tunn.update_timers(&mut out), peer)
                {
                    udp_sock.send_to(d, peer).unwrap();
                }
            }
        }
    });

    FakeServer {
        addr,
        stop,
        thread: Some(thread),
    }
}

enum Dest<'a> {
    Domain(&'a str, u16),
    V4([u8; 4], u16),
}

/// Runs the SOCKS5 handshake; returns the reply code and, on success, the stream.
fn socks_connect(port: u16, dest: Dest<'_>) -> (u8, TcpStream) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    s.write_all(&[5, 1, 0]).unwrap();
    let mut b = [0u8; 2];
    s.read_exact(&mut b).unwrap();
    assert_eq!(b, [5, 0]);
    let mut req = vec![5, 1, 0];
    match dest {
        Dest::Domain(name, p) => {
            req.push(3);
            req.push(name.len() as u8);
            req.extend_from_slice(name.as_bytes());
            req.extend_from_slice(&p.to_be_bytes());
        }
        Dest::V4(ip, p) => {
            req.push(1);
            req.extend_from_slice(&ip);
            req.extend_from_slice(&p.to_be_bytes());
        }
    }
    s.write_all(&req).unwrap();
    let mut head = [0u8; 4];
    s.read_exact(&mut head).unwrap();
    assert_eq!(head[0], 5);
    let rest = match head[3] {
        1 => 6,
        4 => 18,
        other => panic!("unexpected bound address type {other}"),
    };
    let mut tail = vec![0u8; rest];
    s.read_exact(&mut tail).unwrap();
    (head[1], s)
}

/// Sends `len` pseudo-random bytes through an echo connection and checks they come back unchanged.
fn echo_roundtrip(stream: TcpStream, len: usize, seed: u8) {
    log::info!("echo: {len} bytes (seed {seed})");
    let data: Vec<u8> = (0..len)
        .map(|i| {
            (i as u32)
                .wrapping_mul(2_654_435_761)
                .rotate_left(seed as u32 % 31) as u8
                ^ seed
        })
        .collect();
    let mut writer = stream.try_clone().unwrap();
    let to_send = data.clone();
    let sender = thread::spawn(move || {
        for chunk in to_send.chunks(7_919) {
            writer.write_all(chunk).unwrap();
        }
        // Half-close: the echo server closes after echoing everything.
        writer.shutdown(Shutdown::Write).unwrap();
    });
    let mut reader = stream;
    let mut got = Vec::with_capacity(len);
    reader.read_to_end(&mut got).unwrap();
    sender.join().unwrap();
    assert_eq!(got.len(), data.len(), "echoed length differs");
    assert!(got == data, "echoed bytes differ");
}

#[test]
fn end_to_end_through_fake_server() {
    init_log();
    let started = Instant::now();
    let server_secret = StaticSecret::random_from_rng(OsRng);
    let client_secret = StaticSecret::random_from_rng(OsRng);
    let server_public = PublicKey::from(&server_secret);
    let client_public = PublicKey::from(&client_secret);
    let server = start_server(server_secret, client_public);

    let conf = format!(
        "[Interface]\nPrivateKey = {}\nAddress = 10.0.0.2/32\nDNS = 10.0.0.1\n\n\
         [Peer]\nPublicKey = {}\nAllowedIPs = 0.0.0.0/0\nEndpoint = {}\nPersistentKeepalive = 25\n",
        BASE64.encode(client_secret.to_bytes()),
        BASE64.encode(server_public.as_bytes()),
        server.addr
    );
    let config = WireGuardConfig::parse(&conf).unwrap();
    let tunnel = Tunnel::start(config).unwrap();
    let port = tunnel.socks_port();
    assert_ne!(port, 0);

    // The handshake runs in the background right after start.
    let deadline = Instant::now() + Duration::from_secs(10);
    while !tunnel.status().handshake_done {
        assert!(
            Instant::now() < deadline,
            "handshake did not complete: {:?}",
            tunnel.status()
        );
        thread::sleep(Duration::from_millis(20));
    }

    // By domain name (resolved through the tunnel's DNS) and by IP.
    let (code, s) = socks_connect(port, Dest::Domain("example.test", 80));
    assert_eq!(code, 0);
    echo_roundtrip(s, 20_000, 1);
    let (code, s) = socks_connect(port, Dest::V4(SERVER_IP, 80));
    assert_eq!(code, 0);
    echo_roundtrip(s, 50_000, 2);
    // Second domain lookup comes from the cache.
    let (code, s) = socks_connect(port, Dest::Domain("EXAMPLE.test.", 80));
    assert_eq!(code, 0);
    echo_roundtrip(s, 3_000, 3);

    // A few MB to exercise windowing and backpressure.
    let (code, s) = socks_connect(port, Dest::V4(SERVER_IP, 80));
    assert_eq!(code, 0);
    let big = Instant::now();
    echo_roundtrip(s, 4 * 1024 * 1024, 4);
    log::info!("4 MiB echoed in {:?}", big.elapsed());

    // Several connections at once.
    let parallel: Vec<_> = (0..6)
        .map(|i| {
            thread::spawn(move || {
                let (code, s) = socks_connect(port, Dest::Domain("example.test", 80));
                assert_eq!(code, 0);
                echo_roundtrip(s, 200_000 + i * 1000, 10 + i as u8);
            })
        })
        .collect();
    for t in parallel {
        t.join().unwrap();
    }

    // Many short connections must not leak sockets.
    for i in 0..40 {
        let (code, s) = socks_connect(port, Dest::V4(SERVER_IP, 80));
        assert_eq!(code, 0);
        echo_roundtrip(s, 100, i);
    }

    // Every finished connection's socket is gone from the socket set.
    let deadline = Instant::now() + Duration::from_secs(5);
    while tunnel.open_connections() != 0 {
        assert!(
            Instant::now() < deadline,
            "{} sockets left open",
            tunnel.open_connections()
        );
        thread::sleep(Duration::from_millis(10));
    }

    // Error replies.
    let (code, _) = socks_connect(port, Dest::V4(SERVER_IP, 81));
    assert_eq!(code, 0x05, "closed port must be refused");
    let (code, _) = socks_connect(port, Dest::Domain("missing.test", 80));
    assert_eq!(code, 0x04, "unknown name must be host unreachable");

    // Client closes without half-close while data is in flight: the tunnel must still clean up.
    for _ in 0..5 {
        let (code, mut s) = socks_connect(port, Dest::V4(SERVER_IP, 80));
        assert_eq!(code, 0);
        s.write_all(&vec![7u8; 100_000]).unwrap();
        drop(s);
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    while tunnel.open_connections() != 0 {
        assert!(
            Instant::now() < deadline,
            "{} sockets left after abrupt closes",
            tunnel.open_connections()
        );
        thread::sleep(Duration::from_millis(10));
    }

    let status = tunnel.status();
    assert!(status.handshake_done);
    assert!(
        status.rx_bytes > 4 * 1024 * 1024 && status.tx_bytes > 4 * 1024 * 1024,
        "{status:?}"
    );

    tunnel.stop();
    assert!(tunnel.is_stopped());
    drop(tunnel);
    drop(server);
    assert!(
        started.elapsed() < Duration::from_secs(30),
        "took {:?}",
        started.elapsed()
    );
}

#[test]
fn tunnel_is_send_and_sync() {
    fn check<T: Send + Sync>() {}
    check::<Tunnel>();
}

#[test]
fn unreachable_endpoint_does_not_block_start() {
    // A port nothing listens on: start returns at once, stop ends cleanly.
    let (private, public) = {
        let s = StaticSecret::random_from_rng(OsRng);
        let p = PublicKey::from(&s);
        (BASE64.encode(s.to_bytes()), BASE64.encode(p.as_bytes()))
    };
    let free = UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let conf = format!(
        "[Interface]\nPrivateKey = {private}\nAddress = 10.9.0.2/32\n[Peer]\nPublicKey = {public}\nEndpoint = {free}\n"
    );
    let tunnel = Tunnel::start(WireGuardConfig::parse(&conf).unwrap()).unwrap();
    thread::sleep(Duration::from_millis(200));
    assert!(!tunnel.status().handshake_done);
    let t = Instant::now();
    tunnel.stop();
    assert!(t.elapsed() < Duration::from_secs(3));
}

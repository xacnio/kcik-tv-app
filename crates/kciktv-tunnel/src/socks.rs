//! A minimal SOCKS5 server (RFC 1928): no-auth method, CONNECT command, IPv4 / IPv6 / domain-name targets.

use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use crate::engine::{
    Command, ConnectFailure, ConnectRequest, FromClient, Shared, Target, ToClient,
};

const VERSION: u8 = 5;
const METHOD_NO_AUTH: u8 = 0;
const METHOD_NONE_ACCEPTABLE: u8 = 0xFF;
const CMD_CONNECT: u8 = 1;
const ATYP_V4: u8 = 1;
const ATYP_DOMAIN: u8 = 3;
const ATYP_V6: u8 = 4;

const REP_SUCCESS: u8 = 0x00;
const REP_GENERAL_FAILURE: u8 = 0x01;
const REP_HOST_UNREACHABLE: u8 = 0x04;
const REP_CONNECTION_REFUSED: u8 = 0x05;
const REP_COMMAND_NOT_SUPPORTED: u8 = 0x07;
const REP_ADDRESS_NOT_SUPPORTED: u8 = 0x08;

/// Chunks in flight per direction; with 32 KiB reads that is up to 1 MiB buffered per direction.
const CHANNEL_DEPTH: usize = 32;
const READ_CHUNK: usize = 32 * 1024;
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// A bit longer than the tunnel's own 15 s connect timeout, so the tunnel's verdict normally wins.
const REPLY_TIMEOUT: Duration = Duration::from_secs(20);
/// How often a blocked client read wakes up to check for stop / close.
const READ_POLL: Duration = Duration::from_millis(500);
const WRITE_TIMEOUT: Duration = Duration::from_secs(60);

pub(crate) fn run_listener(listener: TcpListener, shared: Arc<Shared>) {
    for incoming in listener.incoming() {
        if shared.stopped() {
            break;
        }
        match incoming {
            Ok(stream) => {
                let shared = shared.clone();
                let spawned = thread::Builder::new()
                    .name("kciktv-socks-conn".into())
                    .spawn(move || handle_client(stream, shared));
                if let Err(e) = spawned {
                    log::warn!("socks: cannot spawn a connection thread: {e}");
                }
            }
            Err(e) => {
                log::debug!("socks: accept failed: {e}");
                thread::sleep(Duration::from_millis(20));
            }
        }
    }
    log::debug!("socks: listener stopped");
}

fn reply(stream: &mut TcpStream, code: u8, bound: SocketAddr) -> io::Result<()> {
    let mut out = vec![VERSION, code, 0];
    match bound {
        SocketAddr::V4(a) => {
            out.push(ATYP_V4);
            out.extend_from_slice(&a.ip().octets());
        }
        SocketAddr::V6(a) => {
            out.push(ATYP_V6);
            out.extend_from_slice(&a.ip().octets());
        }
    }
    out.extend_from_slice(&bound.port().to_be_bytes());
    stream.write_all(&out)
}

fn reply_error(stream: &mut TcpStream, code: u8) {
    let _ = reply(stream, code, SocketAddr::from(([0, 0, 0, 0], 0)));
    let _ = stream.shutdown(Shutdown::Both);
}

fn read_u8(stream: &mut TcpStream) -> io::Result<u8> {
    let mut b = [0u8; 1];
    stream.read_exact(&mut b)?;
    Ok(b[0])
}

/// Reads the method negotiation and the request; `Ok(None)` means a reply was already sent.
fn read_request(stream: &mut TcpStream) -> io::Result<Option<Target>> {
    let mut head = [0u8; 2];
    stream.read_exact(&mut head)?;
    if head[0] != VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "not a SOCKS5 client",
        ));
    }
    let mut methods = vec![0u8; head[1] as usize];
    stream.read_exact(&mut methods)?;
    if !methods.contains(&METHOD_NO_AUTH) {
        stream.write_all(&[VERSION, METHOD_NONE_ACCEPTABLE])?;
        return Ok(None);
    }
    stream.write_all(&[VERSION, METHOD_NO_AUTH])?;

    let mut request = [0u8; 4];
    stream.read_exact(&mut request)?;
    if request[0] != VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "bad SOCKS5 request",
        ));
    }
    let target = match request[3] {
        ATYP_V4 => {
            let mut b = [0u8; 6];
            stream.read_exact(&mut b)?;
            let ip = Ipv4Addr::new(b[0], b[1], b[2], b[3]);
            Target::Ip(SocketAddr::new(
                IpAddr::V4(ip),
                u16::from_be_bytes([b[4], b[5]]),
            ))
        }
        ATYP_V6 => {
            let mut b = [0u8; 18];
            stream.read_exact(&mut b)?;
            let mut octets = [0u8; 16];
            octets.copy_from_slice(&b[..16]);
            let ip = Ipv6Addr::from(octets);
            Target::Ip(SocketAddr::new(
                IpAddr::V6(ip),
                u16::from_be_bytes([b[16], b[17]]),
            ))
        }
        ATYP_DOMAIN => {
            let len = read_u8(stream)? as usize;
            let mut b = vec![0u8; len + 2];
            stream.read_exact(&mut b)?;
            let port = u16::from_be_bytes([b[len], b[len + 1]]);
            let Ok(name) = String::from_utf8(b[..len].to_vec()) else {
                reply_error(stream, REP_HOST_UNREACHABLE);
                return Ok(None);
            };
            if name.is_empty() {
                reply_error(stream, REP_HOST_UNREACHABLE);
                return Ok(None);
            }
            Target::Domain(name, port)
        }
        _ => {
            reply_error(stream, REP_ADDRESS_NOT_SUPPORTED);
            return Ok(None);
        }
    };
    if request[1] != CMD_CONNECT {
        reply_error(stream, REP_COMMAND_NOT_SUPPORTED);
        return Ok(None);
    }
    Ok(Some(target))
}

fn handle_client(mut stream: TcpStream, shared: Arc<Shared>) {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT));
    let _ = stream.set_write_timeout(Some(WRITE_TIMEOUT));

    let target = match read_request(&mut stream) {
        Ok(Some(target)) => target,
        Ok(None) => return,
        Err(e) => {
            log::debug!("socks: handshake failed: {e}");
            return;
        }
    };
    let describe = match &target {
        Target::Ip(addr) => addr.to_string(),
        Target::Domain(name, port) => format!("{name}:{port}"),
    };

    let (reply_tx, reply_rx) = mpsc::sync_channel(1);
    let (to_client_tx, to_client_rx) = mpsc::sync_channel::<ToClient>(CHANNEL_DEPTH);
    let (from_client_tx, from_client_rx) = mpsc::sync_channel::<FromClient>(CHANNEL_DEPTH);
    let request = ConnectRequest {
        target,
        reply: reply_tx,
        to_client: to_client_tx,
        from_client: from_client_rx,
    };
    if shared.stopped() || !shared.send_command(Command::Connect(request)) {
        reply_error(&mut stream, REP_GENERAL_FAILURE);
        return;
    }

    let bound = match reply_rx.recv_timeout(REPLY_TIMEOUT) {
        Ok(Ok(bound)) => bound,
        Ok(Err(failure)) => {
            log::debug!("socks: CONNECT {describe} failed: {failure:?}");
            let code = match failure {
                ConnectFailure::General => REP_GENERAL_FAILURE,
                ConnectFailure::HostUnreachable => REP_HOST_UNREACHABLE,
                ConnectFailure::Refused => REP_CONNECTION_REFUSED,
                ConnectFailure::AddressTypeNotSupported => REP_ADDRESS_NOT_SUPPORTED,
            };
            reply_error(&mut stream, code);
            return;
        }
        Err(RecvTimeoutError::Timeout) => {
            log::debug!("socks: CONNECT {describe} timed out");
            reply_error(&mut stream, REP_HOST_UNREACHABLE);
            return;
        }
        Err(RecvTimeoutError::Disconnected) => {
            reply_error(&mut stream, REP_GENERAL_FAILURE);
            return;
        }
    };
    if reply(&mut stream, REP_SUCCESS, bound).is_err() {
        // Dropping the channels makes the tunnel abort the connection.
        return;
    }
    log::debug!("socks: CONNECT {describe} established");

    let closed = Arc::new(AtomicBool::new(false));
    let writer_stream = match stream.try_clone() {
        Ok(s) => s,
        Err(e) => {
            log::debug!("socks: cannot clone the client stream: {e}");
            return;
        }
    };
    {
        let shared = shared.clone();
        let closed = closed.clone();
        let spawned = thread::Builder::new()
            .name("kciktv-socks-write".into())
            .spawn(move || write_to_client(writer_stream, to_client_rx, &shared, &closed));
        if spawned.is_err() {
            return;
        }
    }
    read_from_client(stream, from_client_tx, &shared, &closed);
}

/// Client -> tunnel. A blocking send on the bounded channel is the backpressure towards the client.
fn read_from_client(
    mut stream: TcpStream,
    tx: mpsc::SyncSender<FromClient>,
    shared: &Shared,
    closed: &AtomicBool,
) {
    let _ = stream.set_read_timeout(Some(READ_POLL));
    let mut buf = vec![0u8; READ_CHUNK];
    loop {
        if shared.stopped() || closed.load(Ordering::Acquire) {
            break;
        }
        match stream.read(&mut buf) {
            Ok(0) => {
                if tx.send(FromClient::Eof).is_ok() {
                    shared.waker.wake();
                }
                break;
            }
            Ok(n) => {
                if tx.send(FromClient::Data(buf[..n].to_vec())).is_err() {
                    break;
                }
                shared.waker.wake();
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::Interrupted
                ) => {}
            Err(e) => {
                log::debug!("socks: client read failed: {e}");
                break;
            }
        }
    }
}

/// Tunnel -> client.
fn write_to_client(
    mut stream: TcpStream,
    rx: mpsc::Receiver<ToClient>,
    shared: &Shared,
    closed: &AtomicBool,
) {
    loop {
        match rx.recv() {
            Ok(ToClient::Data(data)) => {
                // Room in the channel again: let the tunnel resume draining the socket.
                shared.waker.wake();
                if let Err(e) = stream.write_all(&data) {
                    log::debug!("socks: client write failed: {e}");
                    break;
                }
            }
            Ok(ToClient::Eof) => {
                let _ = stream.shutdown(Shutdown::Write);
                return;
            }
            Ok(ToClient::Reset) | Err(_) => break,
        }
    }
    closed.store(true, Ordering::Release);
    let _ = stream.shutdown(Shutdown::Both);
}

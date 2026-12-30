//! wg-quick style `.conf` parsing.

use std::fmt;
use std::net::IpAddr;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;

/// An interface address with its prefix length, e.g. `10.2.0.2/32`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InterfaceAddress {
    pub addr: IpAddr,
    pub prefix: u8,
}

impl fmt::Display for InterfaceAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.addr, self.prefix)
    }
}

/// A WireGuard client configuration: one interface and one peer.
#[derive(Clone)]
pub struct WireGuardConfig {
    pub(crate) private_key: [u8; 32],
    pub(crate) addresses: Vec<InterfaceAddress>,
    pub(crate) dns: Vec<IpAddr>,
    pub(crate) mtu: Option<u16>,
    pub(crate) peer_public_key: [u8; 32],
    pub(crate) preshared_key: Option<[u8; 32]>,
    pub(crate) endpoint: String,
    pub(crate) persistent_keepalive: Option<u16>,
}

impl fmt::Debug for WireGuardConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Keys stay out of logs.
        f.debug_struct("WireGuardConfig")
            .field("private_key", &"<redacted>")
            .field("addresses", &self.addresses)
            .field("dns", &self.dns)
            .field("mtu", &self.mtu)
            .field("peer_public_key", &BASE64.encode(self.peer_public_key))
            .field("preshared_key", &self.preshared_key.map(|_| "<redacted>"))
            .field("endpoint", &self.endpoint)
            .field("persistent_keepalive", &self.persistent_keepalive)
            .finish()
    }
}

/// Why a `.conf` could not be used.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ConfigError {
    #[error("line {line}: expected `Key = Value` or a `[Section]` header, found `{text}`")]
    Syntax { line: usize, text: String },
    #[error("line {line}: `{key}` appears outside of an [Interface] or [Peer] section")]
    OutsideSection { line: usize, key: String },
    #[error("the config has no [Interface] PrivateKey")]
    MissingPrivateKey,
    #[error("{field} is not a valid WireGuard key (it must be 32 bytes, base64-encoded)")]
    BadKey { field: &'static str },
    #[error("the config has no [Peer] section")]
    MissingPeer,
    #[error("the [Peer] section has no PublicKey")]
    MissingPublicKey,
    #[error("the [Peer] section has no Endpoint")]
    MissingEndpoint,
    #[error(
        "Endpoint `{0}` is not a valid `host:port` (IPv6 needs brackets: `[2001:db8::1]:51820`)"
    )]
    BadEndpoint(String),
    #[error("the [Interface] section has no Address")]
    MissingAddress,
    #[error("Address `{0}` is not a valid IP address with an optional /prefix")]
    BadAddress(String),
    #[error("MTU `{0}` is not a number between 576 and 65535")]
    BadMtu(String),
    #[error("PersistentKeepalive `{0}` is not a number of seconds (0-65535) or `off`")]
    BadKeepalive(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    None,
    Interface,
    Peer,
    /// A later [Peer] or an unknown section: its keys are ignored.
    Ignored,
}

impl WireGuardConfig {
    /// Parses a wg-quick `.conf` (case-insensitive keys, `#`/`;` comments); only the first [Peer] is used, AllowedIPs ignored.
    pub fn parse(text: &str) -> Result<WireGuardConfig, ConfigError> {
        let mut section = Section::None;
        let mut seen_peer = false;

        let mut private_key = None;
        let mut addresses = Vec::new();
        let mut saw_address = false;
        let mut dns = Vec::new();
        let mut mtu = None;
        let mut peer_public_key = None;
        let mut preshared_key = None;
        let mut endpoint = None;
        let mut persistent_keepalive = None;

        for (index, raw) in text.lines().enumerate() {
            let line_no = index + 1;
            let line = strip_comment(raw).trim();
            if line.is_empty() {
                continue;
            }
            if let Some(name) = line.strip_prefix('[') {
                let name = name.strip_suffix(']').ok_or_else(|| ConfigError::Syntax {
                    line: line_no,
                    text: line.to_string(),
                })?;
                section = match name.trim().to_ascii_lowercase().as_str() {
                    "interface" => Section::Interface,
                    "peer" if !seen_peer => {
                        seen_peer = true;
                        Section::Peer
                    }
                    "peer" => {
                        log::debug!("wireguard config: ignoring an extra [Peer] at line {line_no}");
                        Section::Ignored
                    }
                    other => {
                        log::debug!("wireguard config: ignoring unknown section [{other}]");
                        Section::Ignored
                    }
                };
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                return Err(ConfigError::Syntax {
                    line: line_no,
                    text: line.to_string(),
                });
            };
            let key = key.trim().to_ascii_lowercase();
            let value = value.trim();

            match section {
                Section::None => {
                    return Err(ConfigError::OutsideSection {
                        line: line_no,
                        key: key.to_string(),
                    });
                }
                Section::Ignored => {}
                Section::Interface => match key.as_str() {
                    "privatekey" => private_key = Some(parse_key(value, "PrivateKey")?),
                    "address" => {
                        saw_address = true;
                        for item in split_list(value) {
                            addresses.push(parse_interface_address(item)?);
                        }
                    }
                    "dns" => {
                        for item in split_list(value) {
                            match item.parse::<IpAddr>() {
                                Ok(ip) => dns.push(ip),
                                Err(_) => log::debug!(
                                    "wireguard config: ignoring DNS search domain `{item}`"
                                ),
                            }
                        }
                    }
                    "mtu" => {
                        let parsed = value
                            .parse::<u16>()
                            .ok()
                            .filter(|m| *m >= 576)
                            .ok_or_else(|| ConfigError::BadMtu(value.to_string()))?;
                        mtu = Some(parsed);
                    }
                    other => log::debug!("wireguard config: ignoring [Interface] key `{other}`"),
                },
                Section::Peer => match key.as_str() {
                    "publickey" => peer_public_key = Some(parse_key(value, "PublicKey")?),
                    "presharedkey" => preshared_key = Some(parse_key(value, "PresharedKey")?),
                    "endpoint" => {
                        validate_endpoint(value)?;
                        endpoint = Some(value.to_string());
                    }
                    "persistentkeepalive" => {
                        persistent_keepalive = if value.eq_ignore_ascii_case("off") {
                            None
                        } else {
                            let secs = value
                                .parse::<u16>()
                                .map_err(|_| ConfigError::BadKeepalive(value.to_string()))?;
                            (secs > 0).then_some(secs)
                        };
                    }
                    "allowedips" => {}
                    other => log::debug!("wireguard config: ignoring [Peer] key `{other}`"),
                },
            }
        }

        let private_key = private_key.ok_or(ConfigError::MissingPrivateKey)?;
        if !saw_address || addresses.is_empty() {
            return Err(ConfigError::MissingAddress);
        }
        if !seen_peer {
            return Err(ConfigError::MissingPeer);
        }
        let peer_public_key = peer_public_key.ok_or(ConfigError::MissingPublicKey)?;
        let endpoint = endpoint.ok_or(ConfigError::MissingEndpoint)?;

        Ok(WireGuardConfig {
            private_key,
            addresses,
            dns,
            mtu,
            peer_public_key,
            preshared_key,
            endpoint,
            persistent_keepalive,
        })
    }

    /// The endpoint as written (for the UI), e.g. "nl-free-12.protonvpn.net:51820".
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    /// The first interface address as text (for the UI), e.g. "10.2.0.2/32".
    pub fn address(&self) -> String {
        self.addresses
            .first()
            .map(ToString::to_string)
            .unwrap_or_default()
    }

    pub fn addresses(&self) -> &[InterfaceAddress] {
        &self.addresses
    }

    /// The DNS servers from the config (IP entries only).
    pub fn dns_servers(&self) -> &[IpAddr] {
        &self.dns
    }

    pub fn mtu(&self) -> Option<u16> {
        self.mtu
    }

    /// The persistent keepalive interval in seconds, if set.
    pub fn persistent_keepalive(&self) -> Option<u16> {
        self.persistent_keepalive
    }

    /// The peer's public key, base64-encoded (for the UI).
    pub fn peer_public_key(&self) -> String {
        BASE64.encode(self.peer_public_key)
    }
}

fn strip_comment(line: &str) -> &str {
    match line.find(['#', ';']) {
        Some(pos) => &line[..pos],
        None => line,
    }
}

fn split_list(value: &str) -> impl Iterator<Item = &str> {
    value.split(',').map(str::trim).filter(|s| !s.is_empty())
}

fn parse_key(value: &str, field: &'static str) -> Result<[u8; 32], ConfigError> {
    let bytes = BASE64
        .decode(value.trim())
        .map_err(|_| ConfigError::BadKey { field })?;
    bytes.try_into().map_err(|_| ConfigError::BadKey { field })
}

fn parse_interface_address(item: &str) -> Result<InterfaceAddress, ConfigError> {
    let bad = || ConfigError::BadAddress(item.to_string());
    let (ip_text, prefix_text) = match item.split_once('/') {
        Some((ip, prefix)) => (ip.trim(), Some(prefix.trim())),
        None => (item, None),
    };
    let addr: IpAddr = ip_text.parse().map_err(|_| bad())?;
    let max = if addr.is_ipv4() { 32 } else { 128 };
    let prefix = match prefix_text {
        Some(p) => p.parse::<u8>().ok().filter(|p| *p <= max).ok_or_else(bad)?,
        None => max,
    };
    if addr.is_unspecified() || addr.is_multicast() {
        return Err(bad());
    }
    Ok(InterfaceAddress { addr, prefix })
}

/// Splits `host:port` / `[v6]:port` into host and port.
pub(crate) fn split_endpoint(value: &str) -> Option<(&str, u16)> {
    let (host, port) = if let Some(rest) = value.strip_prefix('[') {
        let (host, rest) = rest.split_once(']')?;
        host.parse::<std::net::Ipv6Addr>().ok()?;
        (host, rest.strip_prefix(':')?)
    } else {
        let (host, port) = value.rsplit_once(':')?;
        // An unbracketed IPv6 address is ambiguous.
        if host.contains(':') {
            return None;
        }
        (host, port)
    };
    let port = port.parse::<u16>().ok().filter(|p| *p != 0)?;
    if host.is_empty() || host.chars().any(char::is_whitespace) {
        return None;
    }
    Some((host, port))
}

fn validate_endpoint(value: &str) -> Result<(), ConfigError> {
    split_endpoint(value)
        .map(|_| ())
        .ok_or_else(|| ConfigError::BadEndpoint(value.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use boringtun::x25519::{PublicKey, StaticSecret};
    use rand_core::OsRng;

    fn keypair() -> (String, String) {
        let secret = StaticSecret::random_from_rng(OsRng);
        let public = PublicKey::from(&secret);
        (
            BASE64.encode(secret.to_bytes()),
            BASE64.encode(public.as_bytes()),
        )
    }

    #[test]
    fn parses_protonvpn_config() {
        let (private, _) = keypair();
        let (_, server_public) = keypair();
        let text = format!(
            "[Interface]\n\
             # Key for kciktv\n\
             # Bouncing = 3\n\
             # NetShield = 0\n\
             PrivateKey = {private}\n\
             Address = 10.2.0.2/32\n\
             DNS = 10.2.0.1\n\
             \n\
             [Peer]\n\
             # NL-FREE#12\n\
             PublicKey = {server_public}\n\
             AllowedIPs = 0.0.0.0/0\n\
             Endpoint = 185.107.56.1:51820\n"
        );
        let cfg = WireGuardConfig::parse(&text).unwrap();
        assert_eq!(cfg.endpoint(), "185.107.56.1:51820");
        assert_eq!(cfg.address(), "10.2.0.2/32");
        assert_eq!(cfg.dns_servers(), &["10.2.0.1".parse::<IpAddr>().unwrap()]);
        assert_eq!(cfg.mtu(), None);
        assert_eq!(cfg.persistent_keepalive(), None);
        assert_eq!(cfg.peer_public_key(), server_public);
        assert_eq!(BASE64.encode(cfg.private_key), private);
        assert!(cfg.preshared_key.is_none());
    }

    #[test]
    fn parses_warp_config() {
        let (private, _) = keypair();
        let (_, server_public) = keypair();
        let (psk, _) = keypair();
        let text = format!(
            "  [interface]  \r\n\
             privatekey={private}\r\n\
             Address = 172.16.0.2/32, 2606:4700:110:8a36:df92:102a:9602:fa18/128\r\n\
             DNS = 1.1.1.1, 2606:4700:4700::1111 ,search.example ; trailing comment\r\n\
             MTU = 1280\r\n\
             [PEER]\r\n\
             PublicKey = {server_public}\r\n\
             PresharedKey = {psk}\r\n\
             AllowedIPs = 0.0.0.0/0\r\n\
             AllowedIPs = ::/0\r\n\
             Endpoint = engage.cloudflareclient.com:2408\r\n\
             PersistentKeepalive = 25\r\n\
             [Peer]\r\n\
             PublicKey = not-even-a-key\r\n\
             Endpoint = ignored.example:1\r\n"
        );
        let cfg = WireGuardConfig::parse(&text).unwrap();
        assert_eq!(cfg.endpoint(), "engage.cloudflareclient.com:2408");
        assert_eq!(cfg.address(), "172.16.0.2/32");
        assert_eq!(cfg.addresses().len(), 2);
        assert_eq!(
            cfg.addresses()[1],
            InterfaceAddress {
                addr: "2606:4700:110:8a36:df92:102a:9602:fa18".parse().unwrap(),
                prefix: 128
            }
        );
        assert_eq!(
            cfg.dns_servers(),
            &[
                "1.1.1.1".parse::<IpAddr>().unwrap(),
                "2606:4700:4700::1111".parse::<IpAddr>().unwrap()
            ]
        );
        assert_eq!(cfg.mtu(), Some(1280));
        assert_eq!(cfg.persistent_keepalive(), Some(25));
        assert_eq!(cfg.peer_public_key(), server_public);
        assert_eq!(cfg.preshared_key.map(|k| BASE64.encode(k)), Some(psk));
        // Debug output never shows the private key.
        assert!(!format!("{cfg:?}").contains(&private));
    }

    #[test]
    fn parses_ipv6_endpoint_and_address_without_prefix() {
        let (private, server_public) = keypair();
        let text = format!(
            "[Interface]\nPrivateKey = {private}\nAddress = 10.8.0.5\n\
             [Peer]\nPublicKey = {server_public}\nEndpoint = [2001:db8::1]:51820\nPersistentKeepalive = off\n"
        );
        let cfg = WireGuardConfig::parse(&text).unwrap();
        assert_eq!(cfg.endpoint(), "[2001:db8::1]:51820");
        assert_eq!(cfg.address(), "10.8.0.5/32");
        assert_eq!(split_endpoint(cfg.endpoint()), Some(("2001:db8::1", 51820)));
    }

    fn config_with(interface: &str, peer: &str) -> String {
        format!("[Interface]\n{interface}\n[Peer]\n{peer}\n")
    }

    #[test]
    fn reports_missing_and_bad_fields() {
        let (private, public) = keypair();
        let good_iface = format!("PrivateKey = {private}\nAddress = 10.0.0.2/32");
        let good_peer = format!("PublicKey = {public}\nEndpoint = 192.0.2.1:51820");

        let err = |text: String| WireGuardConfig::parse(&text).unwrap_err();

        assert_eq!(
            err(config_with("Address = 10.0.0.2/32", &good_peer)),
            ConfigError::MissingPrivateKey
        );
        assert_eq!(
            err(config_with(
                "PrivateKey = abc\nAddress = 10.0.0.2/32",
                &good_peer
            )),
            ConfigError::BadKey {
                field: "PrivateKey"
            }
        );
        // Valid base64 but 16 bytes long.
        assert_eq!(
            err(config_with(
                "PrivateKey = AAAAAAAAAAAAAAAAAAAAAA==\nAddress = 10.0.0.2/32",
                &good_peer
            )),
            ConfigError::BadKey {
                field: "PrivateKey"
            }
        );
        assert_eq!(
            err(config_with(
                &good_iface,
                "PublicKey = %%%\nEndpoint = 192.0.2.1:51820"
            )),
            ConfigError::BadKey { field: "PublicKey" }
        );
        assert_eq!(
            err(config_with(
                &good_iface,
                &format!("{good_peer}\nPresharedKey = nope")
            )),
            ConfigError::BadKey {
                field: "PresharedKey"
            }
        );
        assert_eq!(
            err(format!("[Interface]\n{good_iface}\n")),
            ConfigError::MissingPeer
        );
        assert_eq!(
            err(config_with(&good_iface, "Endpoint = 192.0.2.1:51820")),
            ConfigError::MissingPublicKey
        );
        assert_eq!(
            err(config_with(&good_iface, &format!("PublicKey = {public}"))),
            ConfigError::MissingEndpoint
        );
        assert_eq!(
            err(config_with(
                &good_iface,
                &format!("PublicKey = {public}\nEndpoint = 2001:db8::1:51820")
            )),
            ConfigError::BadEndpoint("2001:db8::1:51820".into())
        );
        assert_eq!(
            err(config_with(
                &good_iface,
                &format!("PublicKey = {public}\nEndpoint = host.example")
            )),
            ConfigError::BadEndpoint("host.example".into())
        );
        assert_eq!(
            err(config_with(&format!("PrivateKey = {private}"), &good_peer)),
            ConfigError::MissingAddress
        );
        assert_eq!(
            err(config_with(
                &format!("PrivateKey = {private}\nAddress = 10.0.0.300/32"),
                &good_peer
            )),
            ConfigError::BadAddress("10.0.0.300/32".into())
        );
        assert_eq!(
            err(config_with(
                &format!("PrivateKey = {private}\nAddress = 10.0.0.2/33"),
                &good_peer
            )),
            ConfigError::BadAddress("10.0.0.2/33".into())
        );
        assert_eq!(
            err(config_with(&format!("{good_iface}\nMTU = big"), &good_peer)),
            ConfigError::BadMtu("big".into())
        );
        assert_eq!(
            err(config_with(
                &good_iface,
                &format!("{good_peer}\nPersistentKeepalive = -1")
            )),
            ConfigError::BadKeepalive("-1".into())
        );
        assert!(matches!(
            err(format!("PrivateKey = {private}\n")),
            ConfigError::OutsideSection { line: 1, .. }
        ));
        assert!(matches!(
            err(config_with(
                &format!("{good_iface}\njust some words"),
                &good_peer
            )),
            ConfigError::Syntax { line: 4, .. }
        ));
        // The message is readable English.
        assert_eq!(
            ConfigError::BadKey {
                field: "PrivateKey"
            }
            .to_string(),
            "PrivateKey is not a valid WireGuard key (it must be 32 bytes, base64-encoded)"
        );
    }
}

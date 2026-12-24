//! The WireGuard file a home router or a VPN service gives. It is read here and written again from what was
//! read, never handed over: wireproxy takes values out of its environment (`$NAME`) and has sections that open
//! other doors than ours.

use std::net::{IpAddr, SocketAddr};

use base64::Engine as _;
use zeroize::Zeroizing;

/// Why a file cannot be used. Its words are the codes of the errors shown on the field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileError {
    /// Not a WireGuard file, or a part of one.
    File,
    /// It leads to one network only (`AllowedIPs`), not to the internet.
    Route,
    /// Its `Endpoint` is not an address on the internet.
    Endpoint,
}

impl FileError {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::File => "wireguard_file",
            Self::Route => "wireguard_route",
            Self::Endpoint => "wireguard_endpoint",
        }
    }
}

/// What is used of a file. Not printed: it holds the private key.
#[derive(Clone)]
pub struct File {
    private_key: Zeroizing<String>,
    addresses: Vec<String>,
    mtu: Option<u16>,
    public_key: String,
    preshared_key: Option<Zeroizing<String>>,
    keepalive: Option<u16>,
    /// The other end: a name or an address, and a port.
    pub host: String,
    pub port: u16,
}

fn key(v: &str) -> Option<String> {
    base64::engine::general_purpose::STANDARD
        .decode(v)
        .ok()
        .filter(|k| k.len() == 32)
        .map(|_| v.to_owned())
}

/// `10.0.0.2/32`, or without its length.
fn network(v: &str) -> Option<(IpAddr, u8)> {
    let (ip, len) = match v.split_once('/') {
        Some((ip, len)) => (ip.trim(), Some(len.trim().parse::<u8>().ok()?)),
        None => (v, None),
    };
    let ip: IpAddr = ip.parse().ok()?;
    let most = if ip.is_ipv4() { 32 } else { 128 };
    let len = len.unwrap_or(most);
    (len <= most).then_some((ip, len))
}

fn list(v: &str) -> impl Iterator<Item = &str> {
    v.split(',').map(str::trim).filter(|s| !s.is_empty())
}

fn endpoint(v: &str) -> Option<(String, u16)> {
    let (host, port) = v.rsplit_once(':')?;
    let port: u16 = port.parse().ok().filter(|p| *p > 0)?;
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let name = host.len() <= 253
        && host.split('.').all(|l| {
            !l.is_empty()
                && l.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        });
    (name || host.parse::<IpAddr>().is_ok()).then(|| (host.to_owned(), port))
}

/// One `[Interface]` or `[Peer]`: its keys in lower case, a repeated one kept each time.
type Section = Vec<(String, String)>;

fn all<'a>(s: &'a Section, name: &'a str) -> impl Iterator<Item = &'a str> {
    s.iter().filter(move |(k, _)| k == name).map(|(_, v)| v.as_str())
}

fn one<'a>(s: &'a Section, name: &'a str) -> Option<&'a str> {
    all(s, name).last()
}

/// Whether what is allowed is the whole internet, in one piece or in the two halves some services write.
fn everywhere(peer: &Section) -> bool {
    let nets: Vec<&str> = all(peer, "allowedips").flat_map(list).collect();
    nets.contains(&"0.0.0.0/0") || (nets.contains(&"0.0.0.0/1") && nets.contains(&"128.0.0.0/1"))
}

/// Reads a file. Of several peers, the one that leads to the internet is used.
pub fn read(text: &str) -> Result<File, FileError> {
    let mut interface: Option<Section> = None;
    let mut peers: Vec<Section> = Vec::new();
    let mut now: Option<bool> = None;
    for line in text.trim_start_matches('\u{feff}').lines() {
        let line = line.split(['#', ';']).next().unwrap_or_default().trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            now = match line.to_ascii_lowercase().as_str() {
                "[interface]" => {
                    interface.get_or_insert_with(Vec::new);
                    Some(true)
                }
                "[peer]" => {
                    peers.push(Vec::new());
                    Some(false)
                }
                _ => return Err(FileError::File),
            };
            continue;
        }
        let (k, v) = line.split_once('=').ok_or(FileError::File)?;
        let to = match now {
            Some(true) => interface.as_mut(),
            Some(false) => peers.last_mut(),
            None => None,
        };
        to.ok_or(FileError::File)?
            .push((k.trim().to_ascii_lowercase(), v.trim().to_owned()));
    }
    let interface = interface.ok_or(FileError::File)?;
    if peers.is_empty() {
        return Err(FileError::File);
    }
    let private_key = one(&interface, "privatekey")
        .and_then(key)
        .ok_or(FileError::File)?;
    let addresses: Vec<String> = all(&interface, "address")
        .flat_map(list)
        .map(|a| network(a).map(|(ip, len)| format!("{ip}/{len}")))
        .collect::<Option<_>>()
        .filter(|a: &Vec<String>| !a.is_empty())
        .ok_or(FileError::File)?;
    let peer = peers.iter().find(|p| everywhere(p)).ok_or(FileError::Route)?;
    let (host, port) = one(peer, "endpoint")
        .and_then(endpoint)
        .ok_or(FileError::Endpoint)?;
    // A written address is checked at once; a name, each time it is resolved.
    if let Ok(ip) = host.parse::<IpAddr>() {
        bragnan_net::check_ip(ip, bragnan_net::Policy::PublicOnly).map_err(|_| FileError::Endpoint)?;
    }
    Ok(File {
        private_key: Zeroizing::new(private_key),
        addresses,
        mtu: one(&interface, "mtu")
            .and_then(|m| m.parse().ok())
            .filter(|m| (576..=1500).contains(m)),
        public_key: one(peer, "publickey").and_then(key).ok_or(FileError::File)?,
        preshared_key: match one(peer, "presharedkey") {
            Some(k) => Some(Zeroizing::new(key(k).ok_or(FileError::File)?)),
            None => None,
        },
        keepalive: one(peer, "persistentkeepalive").and_then(|k| k.parse().ok()),
        host,
        port,
    })
}

impl File {
    /// What wireproxy is given: the other end by an address that was checked, and an HTTP proxy on the loopback.
    pub fn written(&self, end: SocketAddr, proxy: SocketAddr) -> Zeroizing<String> {
        let mut s = String::from("[Interface]\n");
        s.push_str(&format!("PrivateKey = {}\n", self.private_key.as_str()));
        s.push_str(&format!("Address = {}\n", self.addresses.join(", ")));
        if let Some(mtu) = self.mtu {
            s.push_str(&format!("MTU = {mtu}\n"));
        }
        s.push_str(&format!("\n[Peer]\nPublicKey = {}\n", self.public_key));
        if let Some(k) = &self.preshared_key {
            s.push_str(&format!("PresharedKey = {}\n", k.as_str()));
        }
        s.push_str(&format!("Endpoint = {end}\nAllowedIPs = 0.0.0.0/0, ::/0\n"));
        // Behind a home router or a cloud firewall, a silent tunnel is forgotten.
        s.push_str(&format!(
            "PersistentKeepalive = {}\n",
            self.keepalive.unwrap_or(25)
        ));
        s.push_str(&format!("\n[http]\nBindAddress = {proxy}\n"));
        Zeroizing::new(s)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const A: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";
    // cspell:disable-next-line
    const B: &str = "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=";

    fn file(address: &str, allowed: &str, end: &str) -> String {
        format!(
            "\u{feff}[Interface] # home\r\nPrivateKey = {A}\r\nAddress = {address}\r\nDNS = 192.168.1.254\r\n\r\n\
             [Peer]\r\npublickey={B}\r\nAllowedIPs = {allowed}\r\nEndpoint = {end}\r\n"
        )
    }

    fn error(text: &str) -> FileError {
        read(text).err().unwrap()
    }

    #[test]
    fn a_file_of_a_home_router_is_read_and_written_again() {
        let f = read(&file(
            "192.168.27.65/32, fd00::2/128",
            "0.0.0.0/0, 192.168.27.0/27",
            "home.example.org:51820",
        ))
        .unwrap();
        assert_eq!((f.host.as_str(), f.port), ("home.example.org", 51820));
        let out = f.written(
            "9.9.9.9:51820".parse().unwrap(),
            "127.0.0.1:4000".parse().unwrap(),
        );
        for line in [
            &format!("PrivateKey = {A}"),
            "Address = 192.168.27.65/32, fd00::2/128",
            &format!("PublicKey = {B}"),
            "Endpoint = 9.9.9.9:51820",
            "PersistentKeepalive = 25",
            "BindAddress = 127.0.0.1:4000",
        ] {
            assert!(out.lines().any(|l| l == line), "{line}");
        }
    }

    #[test]
    fn the_two_halves_of_the_internet_are_the_internet() {
        assert!(read(&file("10.2.0.2", "0.0.0.0/1, 128.0.0.0/1", "9.9.9.9:443")).is_ok());
        assert_eq!(
            error(&file("10.2.0.2", "0.0.0.0/1", "9.9.9.9:443")),
            FileError::Route
        );
        assert_eq!(
            error(&file("10.2.0.2", "192.168.1.0/24", "9.9.9.9:443")),
            FileError::Route
        );
    }

    #[test]
    fn nothing_but_what_a_tunnel_needs_gets_through() {
        // wireproxy would read its environment, or open another door.
        assert_eq!(
            error(&file("10.2.0.2", "0.0.0.0/0", "9.9.9.9:443").replace(A, "$HOME")),
            FileError::File
        );
        let more = format!(
            "{}[TCPServerTunnel]\nListenPort = 1\n",
            file("10.2.0.2", "0.0.0.0/0", "9.9.9.9:443")
        );
        assert_eq!(error(&more), FileError::File);
        let hooks = file("10.2.0.2", "0.0.0.0/0", "9.9.9.9:443").replace("DNS", "PostUp = sh -c id\r\nDNS");
        let out = read(&hooks)
            .unwrap()
            .written("9.9.9.9:443".parse().unwrap(), "127.0.0.1:1".parse().unwrap());
        assert!(!out.contains("PostUp") && !out.contains("DNS"));
        for bad in ["", "hello", "[Interface]\nPrivateKey = x", "PrivateKey = x"] {
            assert_eq!(error(bad), FileError::File, "{bad}");
        }
    }

    #[test]
    fn the_other_end_is_on_the_internet() {
        for bad in [
            "192.168.1.1:51820",
            "127.0.0.1:1",
            "169.254.169.254:80",
            "[::1]:5",
            "nowhere",
            "a b:5",
            "x:0",
            "$X:5",
        ] {
            assert_eq!(
                error(&file("10.2.0.2", "0.0.0.0/0", bad)),
                FileError::Endpoint,
                "{bad}"
            );
        }
    }
}

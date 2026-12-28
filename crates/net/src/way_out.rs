//! Ways out (ADR-0137): the address a site sees is the one of a proxy the person chose (their home, a
//! VPN, a proxy of their own) instead of the server's.
//!
//! The egress guard comes first and is not theirs to bend. The name of a site is resolved and checked
//! here, and the way out is given an address, never a name: at the other end of a tunnel to a home, a
//! name could be a printer. A way out that fails is a failure: nothing goes directly instead, or the
//! site would see the address the person wanted to keep from it, unless they said that going out matters more
//! ([`Out::or_directly`]).

use std::collections::HashMap;
use std::fmt;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use base64::Engine as _;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;
use url::Url;
use uuid::Uuid;

use crate::{NetError, Policy, check_ip, proxy, validate_url};

const STEP: Duration = Duration::from_secs(15);
/// Largest answer read from an HTTP proxy before the tunnel is open.
const MAX_HEAD: usize = 8 * 1024;
/// A name and a password of SOCKS5 have one byte for their length.
const MAX_LOGIN: usize = 255;
/// Addresses of a site tried through a way out: each costs a round trip to the other end.
const MAX_ADDRESSES: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `CONNECT`, as every HTTP proxy does for HTTPS.
    Http,
    Socks5,
}

/// Why nothing came through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Failure {
    #[error("the way out does not answer")]
    Unreachable,
    #[error("the way out refuses the name or the password")]
    Login,
    #[error("the way out could not reach the site")]
    Site,
    #[error("the address of the way out is not allowed")]
    Address,
    #[error("the way out does not speak this protocol")]
    Protocol,
    /// Of a tunnel: several devices could let the traffic out, or none does.
    #[error("no device to go out by is chosen")]
    Device,
    #[error("the device to go out by is off")]
    DeviceOff,
}

impl Failure {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unreachable => "unreachable",
            Self::Login => "login",
            Self::Site => "site",
            Self::Address => "address",
            Self::Protocol => "protocol",
            Self::Device => "device",
            Self::DeviceOff => "device_off",
        }
    }
}

/// A proxy the traffic goes through. Its password is never printed.
#[derive(Clone, PartialEq, Eq)]
pub struct WayOut {
    kind: Kind,
    host: String,
    port: u16,
    login: Option<(String, String)>,
    policy: Policy,
}

impl fmt::Debug for WayOut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WayOut")
            .field("kind", &self.kind)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("login", &self.login.is_some())
            .finish_non_exhaustive()
    }
}

impl WayOut {
    /// `policy`: whether the proxy itself may be on a private network (one of the instance's own
    /// services). What a member writes is [`Policy::PublicOnly`].
    pub fn new(
        kind: Kind,
        host: &str,
        port: u16,
        login: Option<(String, String)>,
        policy: Policy,
    ) -> Result<Self, NetError> {
        let host = host.trim().trim_start_matches('[').trim_end_matches(']');
        let written = if host.contains(':') {
            format!("[{host}]")
        } else {
            host.to_owned()
        };
        // The rules of every other address: a host and nothing else.
        let url = validate_url(&format!("https://{written}:{port}/"))?;
        if port == 0 || url.path() != "/" || url.query().is_some() {
            return Err(NetError::InvalidUrl);
        }
        if let Some((name, password)) = &login {
            let bad = |s: &str| s.len() > MAX_LOGIN || s.chars().any(char::is_control);
            // A colon would end the name early in an HTTP proxy's header.
            if name.is_empty() || name.contains(':') || bad(name) || bad(password) {
                return Err(NetError::InvalidUrl);
            }
        }
        Ok(Self {
            kind,
            host: url
                .host_str()
                .ok_or(NetError::InvalidUrl)?
                .trim_start_matches('[')
                .trim_end_matches(']')
                .to_owned(),
            port,
            login,
            policy,
        })
    }

    async fn reach(&self) -> Result<TcpStream, Failure> {
        let addrs: Vec<SocketAddr> = match self.host.parse::<IpAddr>() {
            Ok(ip) => vec![SocketAddr::new(ip, self.port)],
            Err(_) => timeout(STEP, tokio::net::lookup_host((self.host.as_str(), self.port)))
                .await
                .map_err(|_| Failure::Unreachable)?
                .map_err(|_| Failure::Unreachable)?
                .collect(),
        };
        for a in &addrs {
            check_ip(a.ip(), self.policy).map_err(|_| Failure::Address)?;
        }
        for a in addrs {
            if let Ok(Ok(s)) = timeout(STEP, TcpStream::connect(a)).await {
                return Ok(s);
            }
        }
        Err(Failure::Unreachable)
    }

    /// A connection to a site, by one of its addresses, already checked by the guard. IPv4 first: few
    /// homes and few proxies go out in IPv6.
    pub async fn connect(&self, site: &[SocketAddr]) -> Result<TcpStream, Failure> {
        let mut to: Vec<SocketAddr> = site.to_vec();
        to.sort_by_key(SocketAddr::is_ipv6);
        let mut failure = Failure::Site;
        for a in to.into_iter().take(MAX_ADDRESSES) {
            let mut s = self.reach().await?;
            let open = async {
                match self.kind {
                    Kind::Http => self.http(&mut s, a).await,
                    Kind::Socks5 => self.socks5(&mut s, a).await,
                }
            };
            match timeout(STEP * 2, open).await {
                Ok(Ok(())) => return Ok(s),
                Ok(Err(Failure::Site)) | Err(_) => failure = Failure::Site,
                Ok(Err(f)) => return Err(f),
            }
        }
        Err(failure)
    }

    async fn http(&self, s: &mut TcpStream, to: SocketAddr) -> Result<(), Failure> {
        let mut head = format!("CONNECT {to} HTTP/1.1\r\nHost: {to}\r\n");
        if let Some((name, password)) = &self.login {
            head.push_str(&format!("Proxy-Authorization: {}\r\n", basic(name, password)));
        }
        head.push_str("\r\n");
        s.write_all(head.as_bytes())
            .await
            .map_err(|_| Failure::Unreachable)?;
        // One byte at a time: what follows the head already belongs to the site.
        let mut answer = Vec::with_capacity(256);
        while !answer.ends_with(b"\r\n\r\n") {
            if answer.len() >= MAX_HEAD {
                return Err(Failure::Protocol);
            }
            answer.push(s.read_u8().await.map_err(|_| Failure::Protocol)?);
        }
        let first = answer.split(|b| *b == b'\r').next().unwrap_or_default();
        let mut words = std::str::from_utf8(first)
            .map_err(|_| Failure::Protocol)?
            .split(' ');
        if !words.next().is_some_and(|v| v.starts_with("HTTP/1.")) {
            return Err(Failure::Protocol);
        }
        match words.next().and_then(|c| c.parse::<u16>().ok()) {
            Some(200..=299) => Ok(()),
            Some(401 | 407) => Err(Failure::Login),
            Some(_) => Err(Failure::Site),
            None => Err(Failure::Protocol),
        }
    }

    /// RFC 1928, and RFC 1929 for the name and the password.
    async fn socks5(&self, s: &mut TcpStream, to: SocketAddr) -> Result<(), Failure> {
        let lost = |_| Failure::Protocol;
        let hello: &[u8] = if self.login.is_some() {
            &[5, 2, 0, 2]
        } else {
            &[5, 1, 0]
        };
        s.write_all(hello).await.map_err(|_| Failure::Unreachable)?;
        let mut chosen = [0u8; 2];
        s.read_exact(&mut chosen).await.map_err(lost)?;
        match (chosen, &self.login) {
            ([5, 0], _) => {}
            ([5, 2], Some((name, password))) => {
                let mut m = vec![1, u8::try_from(name.len()).map_err(|_| Failure::Login)?];
                m.extend_from_slice(name.as_bytes());
                m.push(u8::try_from(password.len()).map_err(|_| Failure::Login)?);
                m.extend_from_slice(password.as_bytes());
                s.write_all(&m).await.map_err(|_| Failure::Unreachable)?;
                let mut told = [0u8; 2];
                s.read_exact(&mut told).await.map_err(|_| Failure::Login)?;
                if told[1] != 0 {
                    return Err(Failure::Login);
                }
            }
            ([5, _], _) => return Err(Failure::Login),
            _ => return Err(Failure::Protocol),
        }
        let mut m = vec![5, 1, 0];
        match to.ip() {
            IpAddr::V4(v4) => {
                m.push(1);
                m.extend_from_slice(&v4.octets());
            }
            IpAddr::V6(v6) => {
                m.push(4);
                m.extend_from_slice(&v6.octets());
            }
        }
        m.extend_from_slice(&to.port().to_be_bytes());
        s.write_all(&m).await.map_err(|_| Failure::Unreachable)?;
        let mut head = [0u8; 4];
        s.read_exact(&mut head).await.map_err(lost)?;
        if head[0] != 5 {
            return Err(Failure::Protocol);
        }
        if head[1] != 0 {
            return Err(Failure::Site);
        }
        // The address the proxy goes out from: read, so that what follows is the site's.
        let rest = match head[3] {
            1 => 4,
            4 => 16,
            3 => usize::from(s.read_u8().await.map_err(lost)?),
            _ => return Err(Failure::Protocol),
        };
        let mut bound = vec![0u8; rest + 2];
        s.read_exact(&mut bound).await.map_err(lost)?;
        Ok(())
    }
}

/// Which sites use a way out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Sites {
    #[default]
    All,
    /// These names and what is under them: `example.com` is also `www.example.com`.
    These(Vec<String>),
}

impl Sites {
    pub fn hold(&self, host: &str) -> bool {
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        match self {
            Self::All => true,
            Self::These(names) => names.iter().any(|n| {
                host.strip_suffix(n.as_str())
                    .is_some_and(|before| before.is_empty() || before.ends_with('.'))
            }),
        }
    }
}

/// A way out as it is given to the service whose proxy uses it (the code sandbox), on the internal network.
#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Written {
    socks5: bool,
    host: String,
    port: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    login: Option<(String, String)>,
    /// One of the instance's own tunnels, on its internal network.
    #[serde(default)]
    internal: bool,
    /// Only these sites; every one without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sites: Option<Vec<String>>,
    /// [`Out::or_directly`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    or_directly: Option<Uuid>,
}

impl Written {
    /// `None` for one that is not open.
    pub fn of(o: &Out) -> Option<Self> {
        let Way::Open(way) = &o.way else { return None };
        Some(Self {
            socks5: way.kind == Kind::Socks5,
            host: way.host.clone(),
            port: way.port,
            login: way.login.clone(),
            internal: way.policy == Policy::AllowPrivate,
            sites: match &o.sites {
                Sites::All => None,
                Sites::These(names) => Some(names.clone()),
            },
            or_directly: o.or_directly,
        })
    }

    /// It goes by a tunnel of the instance, which only what is on its internal network reaches.
    pub fn internal(&self) -> bool {
        self.internal
    }
}

impl fmt::Debug for Written {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Written")
            .field("host", &self.host)
            .field("port", &self.port)
            .finish_non_exhaustive()
    }
}

impl TryFrom<Written> for Out {
    type Error = NetError;

    fn try_from(w: Written) -> Result<Self, NetError> {
        let kind = if w.socks5 { Kind::Socks5 } else { Kind::Http };
        let policy = if w.internal {
            Policy::AllowPrivate
        } else {
            Policy::PublicOnly
        };
        let way = WayOut::new(kind, &w.host, w.port, w.login, policy)?;
        let out = Self::new(way, w.sites.map_or(Sites::All, Sites::These));
        Ok(match w.or_directly {
            Some(id) => out.or_directly(id),
            None => out,
        })
    }
}

#[derive(Debug, Default)]
struct Last {
    failure: Mutex<Option<(Failure, Instant)>>,
    directly: AtomicBool,
}

/// How long one that did not answer is not asked again, when what goes out by it may go directly: every request
/// would wait for it otherwise.
const DOWN: Duration = Duration::from_secs(60);
static LAST_DOWN: LazyLock<Mutex<HashMap<Uuid, Instant>>> = LazyLock::new(Mutex::default);

/// Whether the way out `id` did not answer a moment ago.
pub fn down(id: Uuid) -> bool {
    let mut down = LAST_DOWN.lock().unwrap_or_else(PoisonError::into_inner);
    down.retain(|_, at| at.elapsed() < DOWN);
    down.contains_key(&id)
}

/// The way out `id` does not answer.
pub fn is_down(id: Uuid) {
    let mut down = LAST_DOWN.lock().unwrap_or_else(PoisonError::into_inner);
    down.insert(id, Instant::now());
}

/// The way out `id` works again: a check has just gone out by it.
pub fn is_up(id: Uuid) {
    let mut down = LAST_DOWN.lock().unwrap_or_else(PoisonError::into_inner);
    down.remove(&id);
}

/// Opens a way out: a tunnel takes seconds the first time.
pub type Opener =
    Arc<dyn Fn() -> Pin<Box<dyn Future<Output = Result<WayOut, Failure>> + Send>> + Send + Sync>;

#[derive(Clone)]
enum Way {
    Open(WayOut),
    /// Opened when a request first needs it.
    Later(Opener),
    /// It could not be opened, and nothing goes out by it.
    Closed(Failure),
}

/// A way out and the sites that use it.
#[derive(Clone)]
pub struct Out {
    way: Way,
    /// The others go directly.
    pub sites: Sites,
    or_directly: Option<Uuid>,
    last: Arc<Last>,
}

impl fmt::Debug for Out {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut shown = f.debug_struct("Out");
        match &self.way {
            Way::Open(way) => shown.field("way", way),
            Way::Later(_) => shown.field("way", &"not opened yet"),
            Way::Closed(why) => shown.field("closed", why),
        };
        shown.field("sites", &self.sites).finish_non_exhaustive()
    }
}

impl Out {
    pub fn new(way: WayOut, sites: Sites) -> Self {
        Self {
            way: Way::Open(way),
            sites,
            or_directly: None,
            last: Arc::default(),
        }
    }

    /// When it fails, what goes out by it goes directly: the person chose it for the way out `id`.
    #[must_use]
    pub fn or_directly(mut self, id: Uuid) -> Self {
        self.or_directly = Some(id);
        self
    }

    /// One that is opened by the first request that needs it, for what is prepared while a transaction is open.
    pub fn later(open: Opener, sites: Sites) -> Self {
        Self {
            way: Way::Later(open),
            sites,
            or_directly: None,
            last: Arc::default(),
        }
    }

    /// One that could not be opened: every request by it says why, or goes directly with [`Self::or_directly`].
    pub fn closed(why: Failure, sites: Sites) -> Self {
        Self {
            way: Way::Closed(why),
            sites,
            or_directly: None,
            last: Arc::default(),
        }
    }

    /// Whether something went directly because it failed: who asked says so.
    pub fn went_directly(&self) -> bool {
        self.last.directly.load(Ordering::Relaxed)
    }

    /// A connection to a site by one of its addresses, already checked by the guard; `None` to go directly.
    pub async fn connect(&self, site: &[SocketAddr]) -> Result<Option<TcpStream>, Failure> {
        let asked = match &self.way {
            Way::Closed(why) => Err(*why),
            _ if self.or_directly.is_some_and(down) => Err(Failure::Unreachable),
            Way::Open(way) => way.connect(site).await,
            Way::Later(open) => match open().await {
                Ok(way) => way.connect(site).await,
                Err(why) => Err(why),
            },
        };
        match (asked, self.or_directly) {
            (Ok(s), _) => Ok(Some(s)),
            (Err(f), Some(id)) => {
                // A site it cannot reach says nothing of the others.
                if !matches!(self.way, Way::Closed(_)) && f != Failure::Site && !down(id) {
                    is_down(id);
                }
                self.last.directly.store(true, Ordering::Relaxed);
                Ok(None)
            }
            (Err(f), None) => {
                self.failed(f);
                Err(f)
            }
        }
    }

    fn failed(&self, f: Failure) {
        *self.last.failure.lock().unwrap_or_else(PoisonError::into_inner) = Some((f, Instant::now()));
    }

    /// Why a request that has just failed did: an HTTP client only knows that its proxy said no.
    pub fn why(&self) -> Option<Failure> {
        let last = *self.last.failure.lock().unwrap_or_else(PoisonError::into_inner);
        last.filter(|(_, at)| at.elapsed() < STEP).map(|(f, _)| f)
    }
}

/// A connection to a host by one of its addresses, already checked by the guard for the internet: by the way
/// out when the host uses it.
pub async fn dial(host: &str, addrs: &[SocketAddr], out: Option<&Out>) -> Result<TcpStream, NetError> {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    if let Some(out) = out.filter(|o| o.sites.hold(host))
        && let Some(s) = out.connect(addrs).await?
    {
        return Ok(s);
    }
    for a in addrs {
        if let Ok(Ok(s)) = timeout(STEP, TcpStream::connect(a)).await {
            return Ok(s);
        }
    }
    Err(NetError::Client)
}

/// [`crate::client_for`], by a way out. The client talks to a proxy inside this process, which checks
/// each destination, connects to the address it checked, and asks for a password no one else has.
pub async fn client_by(
    url: &Url,
    policy: Policy,
    wait: Duration,
    out: Option<&Out>,
) -> Result<reqwest::Client, NetError> {
    let host = url.host_str().ok_or(NetError::InvalidUrl)?;
    let Some(out) = out.filter(|o| policy == Policy::PublicOnly && o.sites.hold(host)) else {
        return crate::client_for(url, policy, wait).await;
    };
    // The same answers as without a way out, before anything is opened.
    crate::resolve_checked(url, policy).await?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .map_err(|_| NetError::Client)?;
    let port = listener.local_addr().map_err(|_| NetError::Client)?.port();
    let password = uuid::Uuid::new_v4().simple().to_string();
    let service = proxy::Service {
        rules: Arc::new(proxy::Rules::public()),
        out: Some(Arc::new(out.clone())),
        login: Some(basic("bragnan", &password)),
        log: None,
    };
    // As long as the client, which holds `alive`, then until the last answer is read: a request may take all its
    // time, and one client makes a few of them.
    let (alive, gone) = tokio::sync::oneshot::channel::<()>();
    let serving = tokio::spawn(timeout(wait * 10, proxy::serve_until(listener, service, gone)));
    let address = format!("http://bragnan:{password}@127.0.0.1:{port}");
    let through = reqwest::Proxy::custom(move |_| {
        let _held = &alive;
        Some(address.clone())
    });
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(STEP * 3)
        .timeout(wait)
        .https_only(true)
        .proxy(through)
        .user_agent(concat!("Bragnan/", env!("CARGO_PKG_VERSION")))
        .build();
    if client.is_err() {
        serving.abort();
    }
    client.map_err(|_| NetError::Client)
}

/// The value of `Proxy-Authorization` for a name and a password.
pub fn basic(name: &str, password: &str) -> String {
    let login = base64::engine::general_purpose::STANDARD.encode(format!("{name}:{password}"));
    format!("Basic {login}")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// A proxy that writes down what it is asked, answers `says` in turn, then `site` as the site would.
    async fn proxy(says: Vec<(usize, Vec<u8>)>) -> (u16, tokio::task::JoinHandle<Vec<u8>>) {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let seen = tokio::spawn(async move {
            let (mut s, _) = l.accept().await.unwrap();
            let mut seen = Vec::new();
            for (reads, answer) in says {
                let mut b = vec![0u8; reads];
                s.read_exact(&mut b).await.unwrap();
                seen.extend_from_slice(&b);
                s.write_all(&answer).await.unwrap();
            }
            s.write_all(b"site").await.unwrap();
            seen
        });
        (port, seen)
    }

    fn way(kind: Kind, port: u16, login: Option<(&str, &str)>) -> WayOut {
        let login = login.map(|(a, b)| (a.to_owned(), b.to_owned()));
        WayOut::new(kind, "127.0.0.1", port, login, Policy::AllowPrivate).unwrap()
    }

    fn site() -> Vec<SocketAddr> {
        vec![
            "[2606:4700::1111]:443".parse().unwrap(),
            "93.184.216.34:443".parse().unwrap(),
        ]
    }

    async fn first_words(mut s: TcpStream) -> String {
        let mut out = String::new();
        s.read_to_string(&mut out).await.unwrap();
        out
    }

    #[tokio::test]
    async fn an_http_proxy_is_given_the_checked_address_and_its_login() {
        // cspell:disable-next-line
        let asked = "CONNECT 93.184.216.34:443 HTTP/1.1\r\nHost: 93.184.216.34:443\r\nProxy-Authorization: Basic bWU6cGFzcw==\r\n\r\n";
        let (port, seen) = proxy(vec![(asked.len(), b"HTTP/1.1 200 OK\r\nX: y\r\n\r\n".to_vec())]).await;
        let s = way(Kind::Http, port, Some(("me", "pass")))
            .connect(&site())
            .await
            .unwrap();
        // Not one byte of the site was taken for the proxy's answer.
        assert_eq!(first_words(s).await, "site");
        assert_eq!(String::from_utf8(seen.await.unwrap()).unwrap(), asked);
    }

    #[tokio::test]
    async fn a_socks_proxy_too() {
        let (port, seen) = proxy(vec![
            (4, vec![5, 2]),
            (9, vec![1, 0]),
            (10, vec![5, 0, 0, 1, 1, 2, 3, 4, 0, 80]),
        ])
        .await;
        let s = way(Kind::Socks5, port, Some(("me", "pass")))
            .connect(&site())
            .await
            .unwrap();
        assert_eq!(first_words(s).await, "site");
        let seen = seen.await.unwrap();
        assert_eq!(seen[..4], [5, 2, 0, 2]);
        assert_eq!(seen[4..13], [1, 2, b'm', b'e', 4, b'p', b'a', b's', b's']);
        assert_eq!(seen[13..], [5, 1, 0, 1, 93, 184, 216, 34, 1, 187]);
    }

    #[tokio::test]
    async fn why_nothing_came_through_is_told() {
        let v4 = &site()[1..];
        let ask = "CONNECT 93.184.216.34:443 HTTP/1.1\r\nHost: 93.184.216.34:443\r\n\r\n".len();
        for (answer, failure) in [
            (
                "HTTP/1.1 407 Proxy Authentication Required\r\n\r\n",
                Failure::Login,
            ),
            ("HTTP/1.1 502 Bad Gateway\r\n\r\n", Failure::Site),
            ("SSH-2.0-OpenSSH_9.9\r\n\r\n", Failure::Protocol),
        ] {
            let (port, _) = proxy(vec![(ask, answer.into())]).await;
            assert_eq!(
                way(Kind::Http, port, None).connect(v4).await.unwrap_err(),
                failure
            );
        }
        for (says, failure) in [
            (vec![(3, vec![5, 0xff])], Failure::Login),
            (
                vec![(3, vec![5, 0]), (10, vec![5, 5, 0, 1, 0, 0, 0, 0, 0, 0])],
                Failure::Site,
            ),
            (vec![(3, b"HT".to_vec())], Failure::Protocol),
        ] {
            let (port, _) = proxy(says).await;
            assert_eq!(
                way(Kind::Socks5, port, None).connect(v4).await.unwrap_err(),
                failure
            );
        }
        // Nobody listens there any more.
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        drop(l);
        assert_eq!(
            way(Kind::Http, port, None).connect(v4).await.unwrap_err(),
            Failure::Unreachable
        );
    }

    #[tokio::test]
    async fn what_a_member_writes_is_never_a_private_address() {
        for host in ["127.0.0.1", "10.0.0.1", "::1", "localhost"] {
            let w = WayOut::new(Kind::Socks5, host, 1080, None, Policy::PublicOnly).unwrap();
            assert_eq!(w.connect(&site()).await.unwrap_err(), Failure::Address, "{host}");
        }
        let w = WayOut::new(Kind::Http, "169.254.169.254", 80, None, Policy::AllowPrivate).unwrap();
        assert_eq!(w.connect(&site()).await.unwrap_err(), Failure::Address);
    }

    #[tokio::test]
    async fn one_that_fails_lets_go_directly_only_when_the_person_said_so() {
        let nobody = || {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            way(Kind::Http, l.local_addr().unwrap().port(), None)
        };
        let strict = Out::new(nobody(), Sites::All);
        assert_eq!(strict.connect(&site()).await.unwrap_err(), Failure::Unreachable);
        assert_eq!(strict.why(), Some(Failure::Unreachable));
        assert!(!strict.went_directly());

        let id = Uuid::new_v4();
        let open = Out::new(nobody(), Sites::All).or_directly(id);
        assert!(!down(id));
        assert!(open.connect(&site()).await.unwrap().is_none());
        assert!(open.went_directly() && open.why().is_none());
        // The next ones do not wait for it.
        assert!(down(id));

        // It works, and does not reach this site: the others still go out by it.
        let ask = "CONNECT 93.184.216.34:443 HTTP/1.1\r\nHost: 93.184.216.34:443\r\n\r\n".len();
        let (port, _) = proxy(vec![(ask, b"HTTP/1.1 502 Bad Gateway\r\n\r\n".to_vec())]).await;
        let id = Uuid::new_v4();
        let out = Out::new(way(Kind::Http, port, None), Sites::All).or_directly(id);
        assert!(out.connect(&site()[1..]).await.unwrap().is_none());
        assert!(out.went_directly() && !down(id));

        let closed = Out::closed(Failure::DeviceOff, Sites::All);
        assert_eq!(closed.connect(&site()).await.unwrap_err(), Failure::DeviceOff);
        assert_eq!(closed.why(), Some(Failure::DeviceOff));
        assert!(Written::of(&closed).is_none());
        let later = Out::later(Arc::new(|| Box::pin(async { Err(Failure::Device) })), Sites::All);
        assert_eq!(later.connect(&site()).await.unwrap_err(), Failure::Device);
        let closed = closed.or_directly(id);
        assert!(closed.connect(&site()).await.unwrap().is_none() && closed.went_directly());
        let again = Out::try_from(Written::of(&open).unwrap()).unwrap();
        assert_eq!(again.or_directly, open.or_directly);
    }

    #[test]
    fn a_way_out_is_a_host_and_a_port() {
        let made = |host: &str, port, login: Option<(&str, &str)>| {
            let login = login.map(|(a, b)| (a.to_owned(), b.to_owned()));
            WayOut::new(Kind::Http, host, port, login, Policy::PublicOnly)
        };
        assert!(made("proxy.example.com", 8080, None).is_ok());
        assert!(made("[2606:4700::1111]", 8080, None).is_ok());
        for bad in [
            "",
            "a b",
            "u:p@proxy.example",
            "proxy.example/x",
            "proxy.example?x",
            "http://proxy.example",
        ] {
            assert!(made(bad, 8080, None).is_err(), "{bad}");
        }
        assert!(made("proxy.example", 0, None).is_err());
        for login in [
            ("", "x"),
            ("a:b", "x"),
            ("a", "x\r\nHost: evil"),
            ("a", &"x".repeat(256)),
        ] {
            assert!(made("proxy.example", 1, Some(login)).is_err());
        }
        let shown = format!(
            "{:?}",
            made("proxy.example", 1, Some(("me", "a-secret"))).unwrap()
        );
        assert!(
            !shown.contains("a-secret") && !shown.contains("\"me\""),
            "{shown}"
        );
    }

    #[test]
    fn sites_are_names_and_what_is_under_them() {
        let these = Sites::These(vec!["example.fr".into()]);
        assert!(these.hold("example.fr") && these.hold("www.Example.fr."));
        assert!(!these.hold("my-example.fr") && !these.hold("example.fr.evil.example"));
        assert!(Sites::All.hold("anything.example"));
    }
}

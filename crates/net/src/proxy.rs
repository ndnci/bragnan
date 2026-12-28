//! Egress proxy (X-002): the only way out for programs that are allowed some network, such as
//! sandbox runs (ADR-0026). An HTTP proxy that understands `CONNECT host:port` (HTTPS and any
//! TLS) and plain `http://` requests, and nothing else.
//!
//! Every destination passes the rules, then the egress guard: the name is resolved by the proxy
//! (the client needs no DNS), every address is checked (cloud metadata always refused, private
//! networks only for a `host:port` listed as private), and the proxy connects to the address it
//! checked, so a second lookup cannot point elsewhere. Each destination is recorded, refused ones
//! included, so that the caller can show where a program went.

use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinSet;
use tokio::time::timeout;

use crate::way_out::{Failure, Out};
use crate::{Policy, check_ip};

/// Largest request head read from a client.
const MAX_HEAD: usize = 16 * 1024;
const HEAD_TIMEOUT: Duration = Duration::from_secs(10);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Destinations one proxy serves in its life, refused ones included.
pub const MAX_CONNECTIONS: usize = 256;
/// Ports reachable on hosts allowed by name (private `host:port` entries name their own).
const WEB_PORTS: [u16; 2] = [80, 443];

#[derive(Debug, Clone, PartialEq, Eq)]
enum HostPattern {
    Exact(String),
    /// `*.example.com`, stored as `.example.com`: its subdomains, not the domain itself.
    Subdomains(String),
}

/// Which destinations are allowed. Empty rules allow nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rules {
    any_public: bool,
    /// Public destinations on every port, not only those of the web.
    any_port: bool,
    hosts: Vec<HostPattern>,
    private: Vec<(String, u16)>,
    /// Rules a destination must also pass: an instance's own list inside the controller's.
    within: Option<Box<Rules>>,
}

/// Most entries in a list of allowed sites.
pub const MAX_SITES: usize = 100;

/// Why a destination was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The host is not in the rules.
    NotAllowed,
    /// The port is not 80 or 443, and the destination is not a listed private one.
    Port,
    /// The host resolves to an address the egress guard refuses.
    Address,
    Unresolvable,
    Unreachable,
    /// Too many destinations for one proxy.
    Limit,
    /// Not a request the proxy understands.
    BadRequest,
    /// The way out the person chose let nothing through, and they do not let it go directly instead.
    WayOut(Failure),
}

impl Refusal {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotAllowed => "not_allowed",
            Self::Port => "port",
            Self::Address => "address",
            Self::Unresolvable => "unresolvable",
            Self::Unreachable => "unreachable",
            Self::Limit => "limit",
            Self::BadRequest => "bad_request",
            Self::WayOut(Failure::Login) => "way_out_login",
            Self::WayOut(Failure::Site) => "way_out_site",
            Self::WayOut(_) => "way_out",
        }
    }
}

/// One destination asked of the proxy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Destination {
    pub host: String,
    pub port: u16,
    pub refused: Option<Refusal>,
    /// Bytes sent and received so far.
    pub sent: u64,
    pub received: u64,
}

/// How a proxy serves: what it may reach, where that goes out, who may use it and who reads what it saw.
#[derive(Debug, Clone, Default)]
pub struct Service {
    pub rules: Arc<Rules>,
    pub out: Option<Arc<Out>>,
    /// The value of `Proxy-Authorization` asked for: for a proxy others could find.
    pub login: Option<String>,
    /// Without one, nothing is written down and [`MAX_CONNECTIONS`] is not counted.
    pub log: Option<Log>,
}

/// What a proxy saw, shared with its owner.
pub type Log = Arc<Mutex<Vec<Destination>>>;

/// Lower case, without a trailing dot or IPv6 brackets.
fn normalize(host: &str) -> String {
    host.trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_ascii_lowercase()
}

fn valid_name(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && (host.parse::<IpAddr>().is_ok()
            || host.split('.').all(|l| {
                !l.is_empty() && l.len() <= 63 && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            }))
}

impl Rules {
    /// Every public address, on every port: what the core's own requests may reach
    /// ([`Policy::PublicOnly`]).
    pub fn public() -> Self {
        Self {
            any_public: true,
            any_port: true,
            ..Self::default()
        }
    }

    /// `allow`: comma-separated host names, `*.domain` for a domain's subdomains, or `*` for every
    /// public host; ports 80 and 443. `private`: comma-separated `host:port` destinations that may
    /// be on a private network (a LAN service); cloud metadata addresses stay refused.
    pub fn parse(allow: &str, private: &str) -> Result<Self, String> {
        let mut rules = Self::default();
        for entry in allow.split(',').map(str::trim).filter(|e| !e.is_empty()) {
            if entry == "*" {
                rules.any_public = true;
            } else if let Some(domain) = entry.strip_prefix("*.") {
                let domain = normalize(domain);
                if !valid_name(&domain) || domain.parse::<IpAddr>().is_ok() {
                    return Err(format!("{entry}: not a domain"));
                }
                rules.hosts.push(HostPattern::Subdomains(format!(".{domain}")));
            } else {
                let host = normalize(entry);
                if !valid_name(&host) {
                    return Err(format!("{entry}: not a host name"));
                }
                rules.hosts.push(HostPattern::Exact(host));
            }
        }
        for entry in private.split(',').map(str::trim).filter(|e| !e.is_empty()) {
            let (host, port) = entry
                .rsplit_once(':')
                .ok_or_else(|| format!("{entry}: expected host:port"))?;
            let host = normalize(host);
            let port: u16 = port
                .parse()
                .ok()
                .filter(|p| *p > 0)
                .ok_or_else(|| format!("{entry}: not a port"))?;
            if !valid_name(&host) {
                return Err(format!("{entry}: not a host"));
            }
            rules.private.push((host, port));
        }
        Ok(rules)
    }

    /// Rules from one list of sites: host names, `*.domain`, `*`, or `host:port` for a private
    /// destination. At most [`MAX_SITES`].
    pub fn from_sites(sites: &[String]) -> Result<Self, String> {
        if sites.len() > MAX_SITES {
            return Err(format!("at most {MAX_SITES} sites"));
        }
        let (private, public): (Vec<&String>, Vec<&String>) = sites.iter().partition(|s| {
            s.trim()
                .rsplit_once(':')
                .is_some_and(|(_, p)| p.parse::<u16>().is_ok())
        });
        let join = |v: Vec<&String>| v.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(",");
        Self::parse(&join(public), &join(private))
    }

    /// These rules, with every destination also checked against `inner`: a narrower list never
    /// allows more than these rules do.
    pub fn narrowed(&self, inner: Rules) -> Self {
        let mut r = self.clone();
        r.within = Some(Box::new(inner));
        r
    }

    /// The entries, as they would be written: for an administrator to see what is allowed.
    pub fn sites(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.any_public {
            out.push("*".to_owned());
        }
        for h in &self.hosts {
            out.push(match h {
                HostPattern::Exact(h) => h.clone(),
                HostPattern::Subdomains(s) => format!("*{s}"),
            });
        }
        out.extend(self.private.iter().map(|(h, p)| {
            if h.contains(':') {
                format!("[{h}]:{p}")
            } else {
                format!("{h}:{p}")
            }
        }));
        out
    }

    /// Whether any destination at all is allowed.
    pub fn is_empty(&self) -> bool {
        (!self.any_public && self.hosts.is_empty() && self.private.is_empty())
            || self.within.as_ref().is_some_and(|w| w.is_empty())
    }

    /// The egress policy for a destination, or why it is refused before any lookup.
    pub fn decide(&self, host: &str, port: u16) -> Result<Policy, Refusal> {
        let outer = self.decide_own(host, port)?;
        let Some(inner) = &self.within else {
            return Ok(outer);
        };
        // Private destinations need both lists to name them.
        match (outer, inner.decide(host, port)?) {
            (Policy::AllowPrivate, Policy::AllowPrivate) => Ok(Policy::AllowPrivate),
            _ => Ok(Policy::PublicOnly),
        }
    }

    fn decide_own(&self, host: &str, port: u16) -> Result<Policy, Refusal> {
        let host = normalize(host);
        if !valid_name(&host) {
            return Err(Refusal::BadRequest);
        }
        if self.private.iter().any(|(h, p)| *h == host && *p == port) {
            return Ok(Policy::AllowPrivate);
        }
        let named = self.any_public
            || self.hosts.iter().any(|p| match p {
                HostPattern::Exact(h) => *h == host,
                HostPattern::Subdomains(s) => host.ends_with(s.as_str()),
            });
        if !named {
            return Err(Refusal::NotAllowed);
        }
        if !self.any_port && !WEB_PORTS.contains(&port) {
            return Err(Refusal::Port);
        }
        Ok(Policy::PublicOnly)
    }
}

/// Resolves and checks a destination, then connects to an address that passed, through the way out when
/// there is one.
async fn connect(rules: &Rules, host: &str, port: u16, out: Option<&Out>) -> Result<TcpStream, Refusal> {
    let policy = rules.decide(host, port)?;
    let host = normalize(host);
    let addrs: Vec<SocketAddr> = match host.parse::<IpAddr>() {
        Ok(ip) => vec![SocketAddr::new(ip, port)],
        Err(_) => timeout(CONNECT_TIMEOUT, tokio::net::lookup_host((host.as_str(), port)))
            .await
            .map_err(|_| Refusal::Unresolvable)?
            .map_err(|_| Refusal::Unresolvable)?
            .collect(),
    };
    if addrs.is_empty() {
        return Err(Refusal::Unresolvable);
    }
    // Every address must pass, as for the core's own requests.
    for a in &addrs {
        check_ip(a.ip(), policy).map_err(|_| Refusal::Address)?;
    }
    // A service of the private network is reached from here: no way out leads to it.
    if policy == Policy::PublicOnly
        && let Some(out) = out.filter(|o| o.sites.hold(&host))
    {
        match out.connect(&addrs).await {
            Ok(Some(s)) => return Ok(s),
            // The person lets it go directly when the way out fails.
            Ok(None) => {}
            Err(f) => return Err(Refusal::WayOut(f)),
        }
    }
    for a in addrs {
        if let Ok(Ok(s)) = timeout(CONNECT_TIMEOUT, TcpStream::connect(a)).await {
            return Ok(s);
        }
    }
    Err(Refusal::Unreachable)
}

enum Request {
    Connect,
    /// A plain HTTP request, rewritten for the origin server.
    Forward(Vec<u8>),
}

struct Parsed {
    host: String,
    port: u16,
    /// What the client sent as `Proxy-Authorization`.
    login: Option<String>,
    request: Request,
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// Reads up to the end of the request head; returns the head and whatever followed it.
async fn read_head(s: &mut TcpStream) -> Option<(Vec<u8>, Vec<u8>)> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 2048];
    loop {
        let n = s.read(&mut chunk).await.ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(end) = find(&buf, b"\r\n\r\n") {
            let rest = buf.split_off(end + 4);
            return Some((buf, rest));
        }
        if buf.len() > MAX_HEAD {
            return None;
        }
    }
}

fn parse(head: &[u8]) -> Option<Parsed> {
    let text = std::str::from_utf8(head).ok()?;
    let mut lines = text.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let login = text.split("\r\n").skip(1).find_map(|l| {
        let (name, value) = l.split_once(':')?;
        name.trim()
            .eq_ignore_ascii_case("proxy-authorization")
            .then(|| value.trim().to_owned())
    });
    let (method, target, version) = (first.next()?, first.next()?, first.next()?);
    if first.next().is_some() || !version.starts_with("HTTP/1.") {
        return None;
    }
    if method.eq_ignore_ascii_case("CONNECT") {
        let (host, port) = target.rsplit_once(':')?;
        return Some(Parsed {
            host: normalize(host),
            port: port.parse().ok()?,
            login,
            request: Request::Connect,
        });
    }
    if !method.bytes().all(|b| b.is_ascii_uppercase()) {
        return None;
    }
    let url = url::Url::parse(target).ok()?;
    if url.scheme() != "http" || !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    let host = normalize(url.host_str()?);
    let port = url.port_or_known_default()?;
    let path = &url[url::Position::BeforePath..url::Position::AfterQuery];
    let authority = match url.port() {
        Some(p) => format!("{}:{p}", url.host_str()?),
        None => url.host_str()?.to_owned(),
    };
    let mut out = format!("{method} {path} {version}\r\nHost: {authority}\r\n");
    for line in lines.filter(|l| !l.is_empty()) {
        let name = line
            .split(':')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        // Hop-by-hop and proxy headers stay here; the host is the one the rules checked.
        if matches!(
            name.as_str(),
            "host" | "connection" | "proxy-connection" | "proxy-authorization" | "keep-alive"
        ) {
            continue;
        }
        out.push_str(line);
        out.push_str("\r\n");
    }
    out.push_str("Connection: close\r\n\r\n");
    Some(Parsed {
        host,
        port,
        login,
        request: Request::Forward(out.into_bytes()),
    })
}

fn status(code: u16, reason: &str) -> Vec<u8> {
    format!("HTTP/1.1 {code} {reason}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").into_bytes()
}

fn refusal_response(r: Refusal) -> Vec<u8> {
    match r {
        Refusal::BadRequest => status(400, "Bad Request"),
        Refusal::Unresolvable | Refusal::Unreachable | Refusal::WayOut(_) => status(502, "Bad Gateway"),
        Refusal::Limit => status(429, "Too Many Requests"),
        Refusal::NotAllowed | Refusal::Port | Refusal::Address => status(403, "Forbidden"),
    }
}

fn record(log: &Log, host: &str, port: u16) -> Option<usize> {
    let mut l = log.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if l.len() >= MAX_CONNECTIONS {
        return None;
    }
    l.push(Destination {
        host: host.to_owned(),
        port,
        refused: None,
        sent: 0,
        received: 0,
    });
    Some(l.len() - 1)
}

fn update(log: &Log, i: usize, f: impl FnOnce(&mut Destination)) {
    let mut l = log.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(d) = l.get_mut(i) {
        f(d);
    }
}

async fn handle(mut client: TcpStream, service: Service) {
    let Ok(Some((head, rest))) = timeout(HEAD_TIMEOUT, read_head(&mut client)).await else {
        let _ = client.write_all(&refusal_response(Refusal::BadRequest)).await;
        return;
    };
    let Some(req) = parse(&head) else {
        let _ = client.write_all(&refusal_response(Refusal::BadRequest)).await;
        return;
    };
    if service
        .login
        .as_deref()
        .is_some_and(|l| req.login.as_deref() != Some(l))
    {
        let _ = client
            .write_all(&status(407, "Proxy Authentication Required"))
            .await;
        return;
    }
    let log = service.log.unwrap_or_default();
    let Some(i) = record(&log, &req.host, req.port) else {
        let _ = client.write_all(&refusal_response(Refusal::Limit)).await;
        return;
    };
    let mut upstream = match connect(&service.rules, &req.host, req.port, service.out.as_deref()).await {
        Ok(s) => s,
        Err(r) => {
            update(&log, i, |d| d.refused = Some(r));
            let _ = client.write_all(&refusal_response(r)).await;
            return;
        }
    };
    let ready = match &req.request {
        Request::Connect => client
            .write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
            .await
            .is_ok(),
        Request::Forward(head) => upstream.write_all(head).await.is_ok(),
    };
    if !ready || (!rest.is_empty() && upstream.write_all(&rest).await.is_err()) {
        return;
    }
    update(&log, i, |d| d.sent = rest.len() as u64);
    let (mut client_r, mut client_w) = client.into_split();
    let (mut up_r, mut up_w) = upstream.into_split();
    tokio::join!(
        pipe(&mut client_r, &mut up_w, &log, i, true),
        pipe(&mut up_r, &mut client_w, &log, i, false),
    );
}

/// Copies one direction until it ends, counting as it goes.
async fn pipe(
    from: &mut (impl AsyncRead + Unpin),
    to: &mut (impl AsyncWrite + Unpin),
    log: &Log,
    i: usize,
    out: bool,
) {
    let mut buf = vec![0u8; 16 * 1024];
    loop {
        let n = match from.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        if to.write_all(&buf[..n]).await.is_err() {
            break;
        }
        update(log, i, |d| {
            if out {
                d.sent += n as u64;
            } else {
                d.received += n as u64;
            }
        });
    }
    let _ = to.shutdown().await;
}

/// Serves the proxy on `listener` until the future is dropped, which also ends every connection
/// it opened.
pub async fn serve(listener: TcpListener, rules: Arc<Rules>, log: Log) {
    let service = Service {
        rules,
        log: Some(log),
        ..Service::default()
    };
    serve_by(listener, service).await;
}

/// [`serve`], with a way out, a password, or without a log.
pub async fn serve_by(listener: TcpListener, service: Service) {
    serve_until(listener, service, std::future::pending::<()>()).await;
}

/// [`serve_by`], until `gone`: then no new connection is taken, and those that are open end by themselves.
pub(crate) async fn serve_until(listener: TcpListener, service: Service, gone: impl Future) {
    let mut conns = JoinSet::new();
    let mut gone = std::pin::pin!(gone);
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                let Ok((stream, _)) = accepted else { continue };
                conns.spawn(handle(stream, service.clone()));
            }
            Some(_) = conns.join_next(), if !conns.is_empty() => {}
            _ = &mut gone => break,
        }
    }
    drop(listener);
    while conns.join_next().await.is_some() {}
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// A program that makes many requests would otherwise keep a port open for each.
    #[tokio::test]
    async fn it_ends_with_what_uses_it() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = listener.local_addr().unwrap();
        let service = Service {
            rules: Arc::new(Rules::public()),
            ..Service::default()
        };
        let (alive, gone) = tokio::sync::oneshot::channel::<()>();
        let serving = tokio::spawn(serve_until(listener, service, gone));
        let mut open = TcpStream::connect(at).await.unwrap();
        // It is served: the answer to something that is not a request.
        open.write_all(b"x\r\n\r\n").await.unwrap();
        let mut answer = Vec::new();
        open.read_to_end(&mut answer).await.unwrap();
        assert!(answer.starts_with(b"HTTP/1.1 400"));
        drop(alive);
        timeout(Duration::from_secs(5), serving).await.unwrap().unwrap();
        assert!(TcpStream::connect(at).await.is_err());
    }

    #[test]
    fn rules_are_parsed_and_applied() {
        let r = Rules::parse(
            "pypi.org, *.pythonhosted.org,Example.COM.",
            "nas.lan:8080,[fd00::1]:9000",
        )
        .unwrap();
        assert_eq!(r.decide("pypi.org", 443), Ok(Policy::PublicOnly));
        assert_eq!(r.decide("files.pythonhosted.org", 443), Ok(Policy::PublicOnly));
        assert_eq!(r.decide("pythonhosted.org", 443), Err(Refusal::NotAllowed));
        assert_eq!(r.decide("example.com", 80), Ok(Policy::PublicOnly));
        assert_eq!(r.decide("evilpypi.org", 443), Err(Refusal::NotAllowed));
        assert_eq!(r.decide("pypi.org", 22), Err(Refusal::Port));
        assert_eq!(r.decide("nas.lan", 8080), Ok(Policy::AllowPrivate));
        assert_eq!(r.decide("nas.lan", 8081), Err(Refusal::NotAllowed));
        assert_eq!(r.decide("[fd00::1]", 9000), Ok(Policy::AllowPrivate));
        assert_eq!(r.decide("bad host", 443), Err(Refusal::BadRequest));

        let any = Rules::parse("*", "").unwrap();
        assert_eq!(any.decide("anything.example", 443), Ok(Policy::PublicOnly));
        assert!(Rules::parse("", " ").unwrap().is_empty());
        assert!(Rules::parse("*.1.2.3.4", "").is_err());
        assert!(Rules::parse("a b", "").is_err());
        assert!(Rules::parse("", "nas.lan").is_err());
        assert!(Rules::parse("", "nas.lan:0").is_err());

        // An instance's own list narrows the controller's, never widens it.
        let sites = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let inner = Rules::from_sites(&sites(&["pypi.org", "github.com", "nas.lan:8080"])).unwrap();
        let n = r.narrowed(inner);
        assert_eq!(n.decide("pypi.org", 443), Ok(Policy::PublicOnly));
        assert_eq!(n.decide("files.pythonhosted.org", 443), Err(Refusal::NotAllowed));
        assert_eq!(n.decide("github.com", 443), Err(Refusal::NotAllowed));
        assert_eq!(n.decide("nas.lan", 8080), Ok(Policy::AllowPrivate));
        let public_only = Rules::from_sites(&sites(&["*"])).unwrap();
        assert_eq!(
            r.narrowed(public_only).decide("nas.lan", 8080),
            Err(Refusal::Port)
        );
        assert!(any.narrowed(Rules::default()).is_empty());
        assert_eq!(
            r.sites(),
            sites(&[
                "pypi.org",
                "*.pythonhosted.org",
                "example.com",
                "nas.lan:8080",
                "[fd00::1]:9000"
            ])
        );
        assert!(Rules::from_sites(&vec!["a.example".to_owned(); MAX_SITES + 1]).is_err());
    }

    #[test]
    fn plain_requests_are_rewritten_for_the_origin() {
        let head = b"GET http://Example.com:8080/a/b?c=d HTTP/1.1\r\nHost: other.example\r\nProxy-Authorization: x\r\nProxy-Connection: keep-alive\r\nAccept: */*\r\n\r\n";
        let p = parse(head).unwrap();
        assert_eq!((p.host.as_str(), p.port), ("example.com", 8080));
        let Request::Forward(out) = p.request else {
            panic!("forward")
        };
        let out = String::from_utf8(out).unwrap();
        assert_eq!(
            out,
            "GET /a/b?c=d HTTP/1.1\r\nHost: example.com:8080\r\nAccept: */*\r\nConnection: close\r\n\r\n"
        );
        let c = parse(b"CONNECT pypi.org:443 HTTP/1.1\r\nHost: pypi.org:443\r\n\r\n").unwrap();
        assert!(matches!(c.request, Request::Connect));
        assert_eq!((c.host.as_str(), c.port), ("pypi.org", 443));
        for bad in [
            &b"GET https://example.com/ HTTP/1.1\r\n\r\n"[..],
            b"GET /relative HTTP/1.1\r\n\r\n",
            b"GET http://u:p@example.com/ HTTP/1.1\r\n\r\n",
            b"CONNECT example.com HTTP/1.1\r\n\r\n",
            b"get http://example.com/ HTTP/1.1\r\n\r\n",
            b"GET http://example.com/ SPDY/3\r\n\r\n",
        ] {
            assert!(parse(bad).is_none(), "{}", String::from_utf8_lossy(bad));
        }
    }

    async fn ask(proxy: SocketAddr, request: &str) -> String {
        let mut s = TcpStream::connect(proxy).await.unwrap();
        s.write_all(request.as_bytes()).await.unwrap();
        let mut out = Vec::new();
        let _ = timeout(Duration::from_secs(5), s.read_to_end(&mut out)).await;
        String::from_utf8_lossy(&out).into_owned()
    }

    #[tokio::test]
    async fn only_allowed_destinations_are_reached_and_all_are_recorded() {
        // An origin on the loopback: private, so reachable only as a listed private destination.
        let origin = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin_port = origin.local_addr().unwrap().port();
        tokio::spawn(async move {
            loop {
                let (mut s, _) = origin.accept().await.unwrap();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 4096];
                    let n = s.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]).into_owned();
                    let body = req.lines().next().unwrap_or_default().to_owned();
                    let _ = s
                        .write_all(
                            format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}", body.len())
                                .as_bytes(),
                        )
                        .await;
                });
            }
        });

        let rules = Rules::parse(
            "localhost",
            &format!("127.0.0.1:{origin_port},169.254.169.254:80"),
        )
        .unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let proxy = listener.local_addr().unwrap();
        let log: Log = Arc::default();
        let server = tokio::spawn(serve(listener, Arc::new(rules), log.clone()));

        // Plain HTTP to the listed private origin: forwarded in origin form.
        let r = ask(
            proxy,
            &format!("GET http://127.0.0.1:{origin_port}/x?y=1 HTTP/1.1\r\nHost: a\r\n\r\n"),
        )
        .await;
        assert!(r.starts_with("HTTP/1.1 200 OK"), "{r}");
        assert!(r.ends_with("GET /x?y=1 HTTP/1.1"), "{r}");

        // CONNECT to it: a tunnel.
        let mut s = TcpStream::connect(proxy).await.unwrap();
        s.write_all(format!("CONNECT 127.0.0.1:{origin_port} HTTP/1.1\r\n\r\n").as_bytes())
            .await
            .unwrap();
        let mut head = [0u8; 39];
        s.read_exact(&mut head).await.unwrap();
        assert_eq!(&head[..], b"HTTP/1.1 200 Connection established\r\n\r\n");
        s.write_all(b"PING tunnel\r\n\r\n").await.unwrap();
        let mut out = Vec::new();
        let _ = timeout(Duration::from_secs(5), s.read_to_end(&mut out)).await;
        assert!(String::from_utf8_lossy(&out).ends_with("PING tunnel"));

        // Allowed by name but private: refused by the guard. Metadata: refused even when listed.
        // Not listed: refused before any lookup. Other ports: refused.
        assert!(
            ask(proxy, "CONNECT localhost:443 HTTP/1.1\r\n\r\n")
                .await
                .starts_with("HTTP/1.1 403")
        );
        assert!(
            ask(
                proxy,
                "GET http://169.254.169.254/latest/meta-data HTTP/1.1\r\n\r\n"
            )
            .await
            .starts_with("HTTP/1.1 403")
        );
        assert!(
            ask(proxy, "CONNECT example.com:443 HTTP/1.1\r\n\r\n")
                .await
                .starts_with("HTTP/1.1 403")
        );
        assert!(
            ask(proxy, "CONNECT localhost:22 HTTP/1.1\r\n\r\n")
                .await
                .starts_with("HTTP/1.1 403")
        );
        assert!(
            ask(proxy, "BREW coffee\r\n\r\n")
                .await
                .starts_with("HTTP/1.1 400")
        );

        let seen = log.lock().unwrap().clone();
        let refusals: Vec<_> = seen
            .iter()
            .map(|d| (d.host.as_str(), d.port, d.refused))
            .collect();
        assert_eq!(
            refusals,
            vec![
                ("127.0.0.1", origin_port, None),
                ("127.0.0.1", origin_port, None),
                ("localhost", 443, Some(Refusal::Address)),
                ("169.254.169.254", 80, Some(Refusal::Address)),
                ("example.com", 443, Some(Refusal::NotAllowed)),
                ("localhost", 22, Some(Refusal::Port)),
            ]
        );
        assert!(seen[0].received > 0 && seen[1].sent >= 15);
        server.abort();
    }
}

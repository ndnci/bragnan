//! The door of a tunnel: an HTTP proxy with a password, that opens connections to public addresses only, and only
//! while the tunnel leads where it should.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use bragnan_core::redact::Secret;
use bragnan_core::token::ct_eq;
use bragnan_net::way_out::{Kind, WayOut};
use bragnan_net::{Policy, check_ip};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;
use tokio::time::timeout;

use crate::tailscale;

/// The name asked for with the password.
pub const USER: &str = "bragnan";
const MAX_HEAD: usize = 4 * 1024;
const HEAD_WAIT: Duration = Duration::from_secs(10);
/// Connections one tunnel carries at the same time.
const MAX_CONNECTIONS: usize = 200;

/// Where a tunnel must lead for a connection to be opened.
#[derive(Debug, Clone)]
pub enum Leads {
    /// wireproxy has no other way out than its tunnel.
    Always,
    /// By this device, which the program behind the socket must name.
    By { socket: PathBuf, device: String },
}

impl Leads {
    pub async fn now(&self) -> bool {
        match self {
            Self::Always => true,
            Self::By { socket, device } => tailscale::status(socket)
                .await
                .is_some_and(|s| s.leads_out_by(device)),
        }
    }
}

pub struct Gate {
    /// The proxy of the program, on the loopback.
    pub inner: SocketAddr,
    pub leads: Leads,
    pub password: Secret<String>,
    /// When a connection was last asked for, in seconds since `born`.
    used: AtomicU64,
    born: Instant,
}

impl Gate {
    pub fn new(inner: SocketAddr, leads: Leads, password: Secret<String>) -> Self {
        Self {
            inner,
            leads,
            password,
            used: AtomicU64::new(0),
            born: Instant::now(),
        }
    }

    pub fn touch(&self) {
        self.used.store(self.born.elapsed().as_secs(), Ordering::Relaxed);
    }

    pub fn idle(&self) -> Duration {
        Duration::from_secs(
            self.born
                .elapsed()
                .as_secs()
                .saturating_sub(self.used.load(Ordering::Relaxed)),
        )
    }

    /// Serves until it is dropped.
    pub async fn serve(self: Arc<Self>, listener: TcpListener) {
        let room = Arc::new(Semaphore::new(MAX_CONNECTIONS));
        loop {
            let Ok((s, _)) = listener.accept().await else {
                // Out of file descriptors, most often: they come back as connections end.
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            };
            let Ok(place) = room.clone().try_acquire_owned() else {
                continue;
            };
            let gate = self.clone();
            tokio::spawn(async move {
                gate.one(s).await;
                drop(place);
            });
        }
    }

    async fn one(&self, mut s: TcpStream) {
        let refuse = match self.open(&mut s).await {
            Ok(mut site) => {
                if s.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
                    .await
                    .is_ok()
                {
                    let _ = tokio::io::copy_bidirectional(&mut s, &mut site).await;
                }
                return;
            }
            Err(status) => status,
        };
        let _ = s
            .write_all(
                format!("HTTP/1.1 {refuse}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n").as_bytes(),
            )
            .await;
    }

    async fn open(&self, s: &mut TcpStream) -> Result<TcpStream, &'static str> {
        let head = timeout(HEAD_WAIT, head(s))
            .await
            .ok()
            .flatten()
            .ok_or("400 Bad Request")?;
        let ask = Asked::read(&head).ok_or("400 Bad Request")?;
        let expected = bragnan_net::way_out::basic(USER, self.password.expose());
        if !ct_eq(ask.login.unwrap_or_default().as_bytes(), expected.as_bytes()) {
            return Err("407 Proxy Authentication Required");
        }
        check_ip(ask.to.ip(), Policy::PublicOnly).map_err(|_| "403 Forbidden")?;
        self.touch();
        if !self.leads.now().await {
            return Err("503 Service Unavailable");
        }
        let program = WayOut::new(
            Kind::Http,
            &self.inner.ip().to_string(),
            self.inner.port(),
            None,
            Policy::AllowPrivate,
        )
        .map_err(|_| "500 Internal Server Error")?;
        let site = program.connect(&[ask.to]).await.map_err(|_| "502 Bad Gateway")?;
        // Asked again now that it is open: if the device went away in between, this connection may be a direct
        // one. It is closed before it carried anything.
        if !self.leads.now().await {
            return Err("503 Service Unavailable");
        }
        Ok(site)
    }
}

/// The request, without a byte of what follows it.
async fn head(s: &mut TcpStream) -> Option<Vec<u8>> {
    let mut head = Vec::with_capacity(256);
    while !head.ends_with(b"\r\n\r\n") {
        if head.len() >= MAX_HEAD {
            return None;
        }
        head.push(s.read_u8().await.ok()?);
    }
    Some(head)
}

struct Asked<'a> {
    to: SocketAddr,
    login: Option<&'a str>,
}

impl<'a> Asked<'a> {
    /// `CONNECT` with an address, never a name: at the other end, a name could be a printer.
    fn read(head: &'a [u8]) -> Option<Self> {
        let text = std::str::from_utf8(head).ok()?;
        let mut lines = text.split("\r\n");
        let mut first = lines.next()?.split(' ');
        let ("CONNECT", to, version) = (first.next()?, first.next()?, first.next()?) else {
            return None;
        };
        if !version.starts_with("HTTP/1.") {
            return None;
        }
        Some(Self {
            to: to.parse().ok()?,
            login: lines
                .filter_map(|l| l.split_once(':'))
                .find(|(k, _)| k.eq_ignore_ascii_case("proxy-authorization"))
                .map(|(_, v)| v.trim()),
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use bragnan_net::way_out::Failure;
    use tokio::net::UnixListener;

    const SITE: &str = "93.184.215.14:443";

    /// A program that says yes to every connection and then speaks for the site.
    async fn program() -> SocketAddr {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = l.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = l.accept().await {
                tokio::spawn(async move {
                    head(&mut s).await.unwrap();
                    s.write_all(b"HTTP/1.1 200 OK\r\n\r\nfrom the site")
                        .await
                        .unwrap();
                });
            }
        });
        at
    }

    /// A socket that gives these answers in turn, the last one for ever.
    fn tailscaled(name: &str, answers: Vec<&'static str>) -> PathBuf {
        let path = std::env::temp_dir().join(format!("bragnan-{name}-{}", uuid::Uuid::now_v7()));
        let l = UnixListener::bind(&path).unwrap();
        tokio::spawn(async move {
            let mut n = 0;
            while let Ok((mut s, _)) = l.accept().await {
                let mut b = [0u8; 256];
                let _ = s.read(&mut b).await;
                let body = answers[n.min(answers.len() - 1)];
                n += 1;
                let _ = s
                    .write_all(format!("HTTP/1.0 200 OK\r\n\r\n{body}").as_bytes())
                    .await;
            }
        });
        path
    }

    async fn ask(leads: Leads, password: &str, to: &str) -> Result<TcpStream, Failure> {
        let gate = Arc::new(Gate::new(program().await, leads, Secret::new("right".into())));
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(gate.serve(l));
        let login = Some((USER.to_owned(), password.to_owned()));
        WayOut::new(Kind::Http, "127.0.0.1", port, login, Policy::AllowPrivate)
            .unwrap()
            .connect(&[to.parse().unwrap()])
            .await
    }

    const ON: &str =
        r#"{"BackendState":"Running","ExitNodeStatus":{"Online":true,"TailscaleIPs":["100.64.0.1/32"]}}"#;
    const GONE: &str = r#"{"BackendState":"Running","ExitNodeStatus":null}"#;

    fn by(socket: &std::path::Path) -> Leads {
        Leads::By {
            socket: socket.to_owned(),
            device: "100.64.0.1".into(),
        }
    }

    #[tokio::test]
    async fn a_connection_goes_through_with_the_password_only() {
        let mut s = ask(Leads::Always, "right", SITE).await.unwrap();
        let mut b = [0u8; 13];
        s.read_exact(&mut b).await.unwrap();
        assert_eq!(&b, b"from the site");
        assert_eq!(
            ask(Leads::Always, "wrong", SITE).await.err(),
            Some(Failure::Login)
        );
    }

    #[tokio::test]
    async fn the_home_behind_the_tunnel_stays_out_of_reach() {
        for to in [
            "192.168.1.1:80",
            "127.0.0.1:22",
            "169.254.169.254:80",
            "[fd00::1]:443",
        ] {
            assert_eq!(
                ask(Leads::Always, "right", to).await.err(),
                Some(Failure::Site),
                "{to}"
            );
        }
    }

    #[tokio::test]
    async fn nothing_passes_when_the_device_is_gone_even_in_between() {
        let on = tailscaled("on", vec![ON]);
        assert!(ask(by(&on), "right", SITE).await.is_ok());
        let gone = tailscaled("gone", vec![GONE]);
        assert!(ask(by(&gone), "right", SITE).await.is_err());
        let between = tailscaled("between", vec![ON, GONE]);
        assert!(ask(by(&between), "right", SITE).await.is_err());
        assert!(
            ask(by(std::path::Path::new("/nowhere/at-all")), "right", SITE)
                .await
                .is_err()
        );
        for p in [on, gone, between] {
            let _ = std::fs::remove_file(p);
        }
    }
}

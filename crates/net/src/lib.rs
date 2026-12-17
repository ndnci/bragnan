//! Outbound HTTP for the core (model providers, connectors, webhooks): every request goes through
//! the egress guard.
//!
//! - URLs: `http`/`https` only, a host is required, no embedded credentials, no fragment.
//! - Resolve-then-check: every resolved address is checked; cloud metadata endpoints are always
//!   blocked, loopback/private/link-local/CGNAT/ULA ranges unless the policy allows private targets.
//! - The checked addresses are pinned in the client (no second DNS lookup → no DNS rebinding).
//! - Redirects are never followed automatically ([`download`] checks each one); public targets must
//!   use HTTPS.

pub mod proxy;

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

pub use reqwest;
pub use url::Url;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum NetError {
    #[error("invalid URL")]
    InvalidUrl,
    #[error("only http and https URLs are allowed")]
    UnsupportedScheme,
    #[error("URLs must not contain credentials")]
    CredentialsInUrl,
    #[error("public endpoints must use HTTPS")]
    HttpsRequired,
    #[error("the host could not be resolved")]
    Unresolvable,
    #[error("the destination address is not allowed")]
    Forbidden,
    #[error("HTTP client error")]
    Client,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Policy {
    /// Only public unicast addresses, HTTPS required (user-supplied endpoints).
    PublicOnly,
    /// Also loopback/private networks, HTTP allowed (administrator-approved local services such
    /// as Ollama). Cloud metadata endpoints remain blocked.
    AllowPrivate,
}

/// Parses and validates a URL for outbound use (no network access).
pub fn validate_url(raw: &str) -> Result<Url, NetError> {
    let url = Url::parse(raw.trim()).map_err(|_| NetError::InvalidUrl)?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(NetError::UnsupportedScheme);
    }
    if url.host_str().is_none_or(str::is_empty) {
        return Err(NetError::InvalidUrl);
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(NetError::CredentialsInUrl);
    }
    if url.fragment().is_some() {
        return Err(NetError::InvalidUrl);
    }
    Ok(url)
}

fn is_metadata(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4 == Ipv4Addr::new(169, 254, 169, 254) || v4 == Ipv4Addr::new(100, 100, 100, 200),
        IpAddr::V6(v6) => v6 == Ipv6Addr::new(0xfd00, 0xec2, 0, 0, 0, 0, 0, 0x254),
    }
}

/// True for every address that is not public unicast internet.
pub fn is_non_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || v4.is_documentation()
                || o[0] == 0
                || (o[0] == 100 && (64..128).contains(&o[1])) // CGNAT 100.64/10
                || (o[0] == 192 && o[1] == 0 && o[2] == 0) // IETF 192.0.0/24
                || (o[0] == 198 && (18..20).contains(&o[1])) // benchmarking 198.18/15
                || o[0] >= 240 // reserved
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_non_public(IpAddr::V4(v4));
            }
            let s = v6.segments();
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (s[0] & 0xfe00) == 0xfc00 // ULA fc00::/7
                || (s[0] & 0xffc0) == 0xfe80 // link-local fe80::/10
                || (s[0] == 0x2001 && s[1] == 0x0db8) // documentation
                || (s[0] == 0x0064 && s[1] == 0xff9b) // NAT64 (embeds IPv4)
                || (s[0] == 0x2002) // 6to4 (embeds IPv4)
        }
    }
}

pub fn check_ip(ip: IpAddr, policy: Policy) -> Result<(), NetError> {
    if is_metadata(ip) {
        return Err(NetError::Forbidden);
    }
    if policy == Policy::PublicOnly && is_non_public(ip) {
        return Err(NetError::Forbidden);
    }
    Ok(())
}

/// Resolves the URL's host and checks every address against the policy.
pub async fn resolve_checked(url: &Url, policy: Policy) -> Result<Vec<SocketAddr>, NetError> {
    if policy == Policy::PublicOnly && url.scheme() != "https" {
        return Err(NetError::HttpsRequired);
    }
    let host = url.host_str().ok_or(NetError::InvalidUrl)?;
    let port = url.port_or_known_default().ok_or(NetError::InvalidUrl)?;
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let addrs: Vec<SocketAddr> = match host.parse::<IpAddr>() {
        Ok(ip) => vec![SocketAddr::new(ip, port)],
        Err(_) => tokio::net::lookup_host((host, port))
            .await
            .map_err(|_| NetError::Unresolvable)?
            .collect(),
    };
    if addrs.is_empty() {
        return Err(NetError::Unresolvable);
    }
    // All addresses must pass: a host resolving to one public and one private address is refused.
    for a in &addrs {
        check_ip(a.ip(), policy)?;
    }
    Ok(addrs)
}

/// Builds an HTTP client bound to the checked addresses of `url`'s host. Use one client per
/// destination host; it refuses redirects and has connect/total timeouts.
pub async fn client_for(url: &Url, policy: Policy, timeout: Duration) -> Result<reqwest::Client, NetError> {
    let addrs = resolve_checked(url, policy).await?;
    let host = url.host_str().ok_or(NetError::InvalidUrl)?;
    let mut builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(timeout)
        .user_agent(concat!("Bragnan/", env!("CARGO_PKG_VERSION")));
    if host.parse::<IpAddr>().is_err() {
        builder = builder.resolve_to_addrs(host, &addrs);
    }
    if policy == Policy::PublicOnly {
        builder = builder.https_only(true);
    }
    builder.build().map_err(|_| NetError::Client)
}

#[derive(Debug, thiserror::Error)]
pub enum DownloadError {
    #[error(transparent)]
    Net(#[from] NetError),
    #[error("the download failed: {0}")]
    Failed(reqwest::Error),
    #[error("the download redirected nowhere")]
    BadRedirect,
    #[error("the server answered {0}")]
    Status(reqwest::StatusCode),
    #[error("the file is larger than expected")]
    TooLarge,
}

/// Most redirects a download follows.
const MAX_HOPS: u8 = 5;

/// Downloads a file of at most `max` bytes. Up to five redirects are followed (release files are
/// often served from another host), each address checked by the guard like the first one.
pub async fn download(
    url: &str,
    policy: Policy,
    timeout: Duration,
    max: usize,
) -> Result<Vec<u8>, DownloadError> {
    let mut url = validate_url(url)?;
    let mut hops = 0;
    let mut res = loop {
        let res = client_for(&url, policy, timeout)
            .await?
            .get(url.clone())
            .send()
            .await
            .map_err(DownloadError::Failed)?;
        if !res.status().is_redirection() || hops == MAX_HOPS {
            break res;
        }
        let next = res
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|l| url.join(l).ok())
            .ok_or(DownloadError::BadRedirect)?;
        url = validate_url(next.as_str())?;
        hops += 1;
    };
    if !res.status().is_success() {
        return Err(DownloadError::Status(res.status()));
    }
    if res.content_length().is_some_and(|n| n > max as u64) {
        return Err(DownloadError::TooLarge);
    }
    // The announced length may be absent or wrong: stop reading as soon as it is too much.
    let mut body = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(DownloadError::Failed)? {
        if body.len() + chunk.len() > max {
            return Err(DownloadError::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED))
    }

    #[test]
    fn classifies_addresses() {
        for bad in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.1.1",
            "100.64.0.1",
            "0.0.0.0",
            "255.255.255.255",
            "224.0.0.1",
            "::1",
            "fc00::1",
            "fe80::1",
            "::ffff:127.0.0.1",
            "64:ff9b::7f00:1",
        ] {
            assert!(is_non_public(ip(bad)), "{bad} must be non-public");
        }
        for good in ["1.1.1.1", "8.8.8.8", "2606:4700:4700::1111", "93.184.216.34"] {
            assert!(!is_non_public(ip(good)), "{good} must be public");
        }
    }

    #[test]
    fn metadata_is_always_blocked() {
        for p in [Policy::PublicOnly, Policy::AllowPrivate] {
            assert_eq!(check_ip(ip("169.254.169.254"), p), Err(NetError::Forbidden));
            assert_eq!(check_ip(ip("fd00:ec2::254"), p), Err(NetError::Forbidden));
        }
        assert!(check_ip(ip("127.0.0.1"), Policy::AllowPrivate).is_ok());
        assert_eq!(
            check_ip(ip("127.0.0.1"), Policy::PublicOnly),
            Err(NetError::Forbidden)
        );
    }

    #[test]
    fn validates_urls() {
        assert!(validate_url("https://api.example.com/v1").is_ok());
        assert_eq!(validate_url("ftp://x.test"), Err(NetError::UnsupportedScheme));
        assert_eq!(
            validate_url("file:///etc/passwd"),
            Err(NetError::UnsupportedScheme)
        );
        assert_eq!(
            validate_url("https://user:pw@x.test"),
            Err(NetError::CredentialsInUrl)
        );
        assert_eq!(validate_url("https://x.test/#frag"), Err(NetError::InvalidUrl));
        assert_eq!(validate_url("not a url"), Err(NetError::InvalidUrl));
    }

    #[tokio::test]
    async fn resolve_checks_policy() {
        let local = validate_url("http://127.0.0.1:11434/v1")
            .unwrap_or_else(|_| Url::parse("http://x").unwrap_or_else(|_| unreachable!()));
        assert_eq!(
            resolve_checked(&local, Policy::PublicOnly).await,
            Err(NetError::HttpsRequired)
        );
        let local_tls = Url::parse("https://127.0.0.1/").unwrap_or_else(|_| unreachable!());
        assert_eq!(
            resolve_checked(&local_tls, Policy::PublicOnly).await,
            Err(NetError::Forbidden)
        );
        assert!(resolve_checked(&local, Policy::AllowPrivate).await.is_ok());
        let localhost = Url::parse("https://localhost/").unwrap_or_else(|_| unreachable!());
        assert_eq!(
            resolve_checked(&localhost, Policy::PublicOnly).await,
            Err(NetError::Forbidden)
        );
        let meta = Url::parse("http://169.254.169.254/latest/meta-data").unwrap_or_else(|_| unreachable!());
        assert_eq!(
            resolve_checked(&meta, Policy::AllowPrivate).await,
            Err(NetError::Forbidden)
        );
    }

    /// A server that answers each path with fixed bytes, for the download tests.
    async fn serve(pages: &'static [(&'static str, &'static str)]) -> String {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        let addr = listener.local_addr().unwrap_or_else(|e| panic!("{e}"));
        tokio::spawn(async move {
            while let Ok((mut s, _)) = listener.accept().await {
                let mut buf = [0u8; 2048];
                let n = s.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).into_owned();
                let path = req.split(' ').nth(1).unwrap_or("/");
                let answer = pages
                    .iter()
                    .find(|(p, _)| *p == path)
                    .map_or("HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\n\r\n", |(_, a)| a);
                let _ = s.write_all(answer.as_bytes()).await;
                let _ = s.shutdown().await;
            }
        });
        format!("http://{addr}")
    }

    #[tokio::test]
    async fn downloads_follow_checked_redirects_and_stop_at_the_limit() {
        let base = serve(&[
            (
                "/a",
                "HTTP/1.1 302 Found\r\nlocation: /b\r\ncontent-length: 0\r\n\r\n",
            ),
            ("/b", "HTTP/1.1 200 OK\r\ncontent-length: 5\r\n\r\nhello"),
            ("/unsized", "HTTP/1.1 200 OK\r\nconnection: close\r\n\r\nhello"),
            (
                "/loop",
                "HTTP/1.1 302 Found\r\nlocation: /loop\r\ncontent-length: 0\r\n\r\n",
            ),
            (
                "/metadata",
                "HTTP/1.1 302 Found\r\nlocation: http://169.254.169.254/latest\r\ncontent-length: 0\r\n\r\n",
            ),
        ])
        .await;
        let get = async |path: &str, max| {
            download(
                &format!("{base}{path}"),
                Policy::AllowPrivate,
                Duration::from_secs(5),
                max,
            )
            .await
        };
        assert_eq!(get("/a", 5).await.ok().as_deref(), Some(&b"hello"[..]));
        assert!(matches!(get("/a", 4).await, Err(DownloadError::TooLarge)));
        assert!(matches!(get("/unsized", 4).await, Err(DownloadError::TooLarge)));
        assert!(matches!(get("/loop", 5).await, Err(DownloadError::Status(s)) if s.is_redirection()));
        assert!(matches!(get("/none", 5).await, Err(DownloadError::Status(s)) if s == 404));
        assert!(matches!(
            get("/metadata", 5).await,
            Err(DownloadError::Net(NetError::Forbidden))
        ));
        assert!(matches!(
            download(
                &format!("{base}/b"),
                Policy::PublicOnly,
                Duration::from_secs(5),
                5
            )
            .await,
            Err(DownloadError::Net(_))
        ));
    }
}

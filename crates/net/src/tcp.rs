//! Plain TCP connections to a service, through the egress guard, for the chat protocols that are
//! neither HTTP nor WebSockets (IRC, XMPP).
//!
//! The address is checked like any other ([`resolve_checked`]) and the connection is made to the
//! checked addresses only. A connection to the internet is encrypted before anything is sent on it
//! ([`tls`]) or right after the protocol's own STARTTLS: [`connect`] is told which, and refuses
//! a plain one outside [`Policy::AllowPrivate`] (a local test server).

use std::sync::Arc;
use std::time::Duration;

use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use tokio_rustls::rustls::pki_types::ServerName;

use crate::{NetError, Policy, resolve_checked, validate_url};

const STEP: Duration = Duration::from_secs(15);

/// Opens a TCP connection to `host:port`. `encrypted` says that TLS comes before anything else is
/// said on it (at once or after STARTTLS): without it, only a private address the policy allows
/// is accepted.
pub async fn connect(host: &str, port: u16, policy: Policy, encrypted: bool) -> Result<TcpStream, NetError> {
    let host = host.trim();
    if host.is_empty() || host.contains(['/', '@', '?', '#']) || port == 0 {
        return Err(NetError::InvalidUrl);
    }
    let bracketed = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.to_owned()
    };
    let scheme = if encrypted { "https" } else { "http" };
    let url = validate_url(&format!("{scheme}://{bracketed}:{port}/"))?;
    let addrs = resolve_checked(&url, policy).await?;
    for a in addrs {
        if let Ok(Ok(s)) = tokio::time::timeout(STEP, TcpStream::connect(a)).await {
            return Ok(s);
        }
    }
    Err(NetError::Client)
}

/// The TLS configuration of [`tls`], which also trusts these authorities (DER): those of a company that signs the
/// certificates of its own servers.
pub fn tls_config_trusting(
    authorities: Vec<Vec<u8>>,
) -> Result<Arc<tokio_rustls::rustls::ClientConfig>, NetError> {
    use tokio_rustls::rustls;
    if authorities.is_empty() {
        return crate::ws::tls_config();
    }
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let verifier = rustls_platform_verifier::Verifier::new_with_extra_roots(
        authorities.into_iter().map(Into::into),
        provider.clone(),
    )
    .map_err(|_| NetError::Client)?;
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|_| NetError::Client)?
        // The verifier of the platform, with these authorities besides: nothing is checked less.
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth();
    Ok(Arc::new(config))
}

/// Encrypts a connection, checking the certificate of `host` against the system's authorities;
/// `alpn` names the protocol for servers that serve several on one port (XMPP's direct TLS).
pub async fn tls(
    stream: TcpStream,
    host: &str,
    alpn: Option<&[u8]>,
) -> Result<TlsStream<TcpStream>, NetError> {
    let host = host.trim().trim_start_matches('[').trim_end_matches(']');
    let name = ServerName::try_from(host.to_owned()).map_err(|_| NetError::InvalidUrl)?;
    let base = crate::ws::tls_config()?;
    let config = match alpn {
        Some(p) => {
            let mut c = (*base).clone();
            c.alpn_protocols = vec![p.to_vec()];
            Arc::new(c)
        }
        None => base,
    };
    tokio::time::timeout(STEP, TlsConnector::from(config).connect(name, stream))
        .await
        .map_err(|_| NetError::Client)?
        .map_err(|_| NetError::Client)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_guard_checks_the_address_and_plain_connections_stay_private() {
        assert_eq!(
            connect("127.0.0.1", 6697, Policy::PublicOnly, true).await.err(),
            Some(NetError::Forbidden)
        );
        assert_eq!(
            connect("169.254.169.254", 6697, Policy::AllowPrivate, true)
                .await
                .err(),
            Some(NetError::Forbidden)
        );
        assert_eq!(
            connect("203.0.113.9", 6667, Policy::PublicOnly, false)
                .await
                .err(),
            Some(NetError::HttpsRequired)
        );
        assert_eq!(
            connect("irc.example/x", 6697, Policy::PublicOnly, true)
                .await
                .err(),
            Some(NetError::InvalidUrl)
        );
        assert_eq!(
            connect("u@irc.example", 6697, Policy::PublicOnly, true)
                .await
                .err(),
            Some(NetError::InvalidUrl)
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(
            connect("127.0.0.1", port, Policy::AllowPrivate, false)
                .await
                .is_ok()
        );
    }
}

//! WebSockets to a service, through the egress guard: some chat apps only send what is written to
//! a bot over a connection the bot keeps open (Discord's Gateway, Slack's Socket Mode, Mattermost,
//! Rocket.Chat).
//!
//! The address is checked like any other ([`resolve_checked`]), the connection is made to the
//! checked addresses only (no second lookup), TLS is done as reqwest does it (aws-lc-rs, the
//! system's certificates), and messages are bounded.

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use rustls_platform_verifier::BuilderVerifierExt;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_rustls::TlsConnector;
use tokio_rustls::rustls::{self, ClientConfig, pki_types::ServerName};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::{HeaderName, HeaderValue};
use url::Url;

pub use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
pub use tokio_tungstenite::tungstenite::{Error as WsError, Message, Utf8Bytes};

use crate::way_out::{self, Out};
use crate::{NetError, Policy, resolve_checked, validate_url};

/// A stream a WebSocket runs on: TLS, or plain TCP to a local test server.
pub trait Io: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}

pub type WebSocket = tokio_tungstenite::WebSocketStream<Box<dyn Io>>;

const STEP: Duration = Duration::from_secs(15);

/// TLS as reqwest does it: aws-lc-rs and the system's certificates (shared with [`crate::tcp`]).
pub(crate) fn tls_config() -> Result<Arc<ClientConfig>, NetError> {
    static CONFIG: OnceLock<Option<Arc<ClientConfig>>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
            let config = ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .ok()?
                .with_platform_verifier()
                .ok()?
                .with_no_client_auth();
            Some(Arc::new(config))
        })
        .clone()
        .ok_or(NetError::Client)
}

/// The address checked by the guard: `wss` as `https`, `ws` as `http` (allowed by
/// [`Policy::AllowPrivate`] only).
fn checked_form(url: &Url) -> Result<(Url, bool), NetError> {
    let secure = match url.scheme() {
        "wss" => true,
        "ws" => false,
        _ => return Err(NetError::UnsupportedScheme),
    };
    let mut http = url.clone();
    http.set_scheme(if secure { "https" } else { "http" })
        .map_err(|()| NetError::InvalidUrl)?;
    Ok((validate_url(http.as_str())?, secure))
}

/// Opens a WebSocket to `raw` (`wss://…`, or `ws://…` to a private address the policy allows),
/// with the given request headers; a message or frame larger than `max_message` bytes closes it.
pub async fn connect(
    raw: &str,
    policy: Policy,
    headers: &[(&str, &str)],
    max_message: usize,
) -> Result<WebSocket, NetError> {
    connect_by(raw, policy, headers, max_message, None).await
}

/// [`connect`], by a way out: for the internet only, a private address is reached from here.
pub async fn connect_by(
    raw: &str,
    policy: Policy,
    headers: &[(&str, &str)],
    max_message: usize,
    out: Option<&Out>,
) -> Result<WebSocket, NetError> {
    let url = Url::parse(raw.trim()).map_err(|_| NetError::InvalidUrl)?;
    let (checked, secure) = checked_form(&url)?;
    let addrs = resolve_checked(&checked, policy).await?;
    let host = checked.host_str().ok_or(NetError::InvalidUrl)?;
    let tcp = way_out::dial(host, &addrs, out.filter(|_| policy == Policy::PublicOnly)).await?;
    let stream: Box<dyn Io> = if secure {
        let host = host.trim_start_matches('[').trim_end_matches(']');
        let name = ServerName::try_from(host.to_owned()).map_err(|_| NetError::InvalidUrl)?;
        let tls = tokio::time::timeout(STEP, TlsConnector::from(tls_config()?).connect(name, tcp))
            .await
            .map_err(|_| NetError::Client)?
            .map_err(|_| NetError::Client)?;
        Box::new(tls)
    } else {
        Box::new(tcp)
    };
    let mut request = url
        .as_str()
        .into_client_request()
        .map_err(|_| NetError::InvalidUrl)?;
    let h = request.headers_mut();
    h.insert(
        "user-agent",
        HeaderValue::from_static(concat!("Bragnan/", env!("CARGO_PKG_VERSION"))),
    );
    for (name, value) in headers {
        let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| NetError::Client)?;
        let mut value = HeaderValue::from_str(value).map_err(|_| NetError::Client)?;
        value.set_sensitive(true);
        h.insert(name, value);
    }
    let config = WebSocketConfig::default()
        .max_message_size(Some(max_message))
        .max_frame_size(Some(max_message));
    let (ws, _) = tokio::time::timeout(
        STEP,
        tokio_tungstenite::client_async_with_config(request, stream, Some(config)),
    )
    .await
    .map_err(|_| NetError::Client)?
    .map_err(|_| NetError::Client)?;
    Ok(ws)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_websocket_addresses_and_checked_as_the_web() {
        let form = |raw: &str| checked_form(&Url::parse(raw).unwrap_or_else(|_| panic!("{raw}")));
        assert_eq!(
            form("wss://gateway.example/?v=10").map(|(u, s)| (u.to_string(), s)),
            Ok(("https://gateway.example/?v=10".to_owned(), true))
        );
        assert_eq!(form("ws://127.0.0.1:9/x").map(|(_, s)| s), Ok(false));
        assert_eq!(
            form("https://x.example/").err(),
            Some(NetError::UnsupportedScheme)
        );
        assert_eq!(
            form("wss://u:p@x.example/").err(),
            Some(NetError::CredentialsInUrl)
        );
    }

    #[tokio::test]
    async fn the_guard_refuses_private_and_plain_addresses_of_the_internet() {
        let refused =
            |raw: &'static str| async move { connect(raw, Policy::PublicOnly, &[], 1024).await.err() };
        assert_eq!(refused("wss://127.0.0.1/").await, Some(NetError::Forbidden));
        assert_eq!(refused("wss://169.254.169.254/").await, Some(NetError::Forbidden));
        assert_eq!(refused("ws://203.0.113.9/").await, Some(NetError::HttpsRequired));
        assert_eq!(
            connect("wss://169.254.169.254/", Policy::AllowPrivate, &[], 1024)
                .await
                .err(),
            Some(NetError::Forbidden)
        );
    }
}

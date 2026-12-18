//! Requests to services: through the egress guard, no redirects, small bodies, and the token
//! endpoint's answers parsed without ever logging them.

use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bragnan_net::{NetError, Url, reqwest};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use crate::{Clients, Failure};

pub(crate) const TIMEOUT: Duration = Duration::from_secs(15);
const MAX_BODY: usize = 64 * 1024;

pub(crate) fn net_failure(e: NetError) -> Failure {
    match e {
        NetError::Forbidden | NetError::HttpsRequired => Failure::NotAllowed,
        NetError::Unresolvable | NetError::Client => Failure::Unreachable,
        _ => Failure::InvalidResponse,
    }
}

pub(crate) struct Reply {
    pub status: u16,
    pub body: Value,
    pub www_authenticate: Option<String>,
}

async fn client(clients: &Clients, raw: &str) -> Result<(reqwest::Client, Url), Failure> {
    let (url, policy) = clients.checked(raw)?;
    let c = bragnan_net::client_for(&url, policy, TIMEOUT)
        .await
        .map_err(net_failure)?;
    Ok((c, url))
}

async fn read(mut res: reqwest::Response) -> Result<Reply, Failure> {
    let status = res.status().as_u16();
    let www_authenticate = res
        .headers()
        .get(reqwest::header::WWW_AUTHENTICATE)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.chars().take(2000).collect());
    let mut buf: Vec<u8> = Vec::new();
    loop {
        match res.chunk().await {
            Ok(Some(c)) => {
                if buf.len() + c.len() > MAX_BODY {
                    return Err(Failure::InvalidResponse);
                }
                buf.extend_from_slice(&c);
            }
            Ok(None) => break,
            Err(_) => return Err(Failure::Unreachable),
        }
    }
    let body = serde_json::from_slice(&buf).unwrap_or(Value::Null);
    buf.zeroize();
    Ok(Reply {
        status,
        body,
        www_authenticate,
    })
}

fn sent(r: Result<reqwest::Response, reqwest::Error>) -> Result<reqwest::Response, Failure> {
    r.map_err(|_| Failure::Unreachable)
}

pub(crate) async fn get_json(clients: &Clients, raw: &str) -> Result<Reply, Failure> {
    let (c, url) = client(clients, raw).await?;
    read(sent(
        c.get(url)
            .header(reqwest::header::ACCEPT, "application/json")
            .send()
            .await,
    )?)
    .await
}

pub(crate) async fn post_json(
    clients: &Clients,
    raw: &str,
    body: &Value,
    accept: &str,
) -> Result<Reply, Failure> {
    let (c, url) = client(clients, raw).await?;
    read(sent(
        c.post(url)
            .header(reqwest::header::ACCEPT, accept)
            .json(body)
            .send()
            .await,
    )?)
    .await
}

/// How Bragnan authenticates at a token or revocation endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Method {
    /// A public client: its ID in the body, PKCE protects the code.
    None,
    /// `client_secret_basic`.
    Basic,
    /// `client_secret_post`.
    Post,
}

impl Method {
    pub fn as_str(self) -> &'static str {
        match self {
            Method::None => "none",
            Method::Basic => "basic",
            Method::Post => "post",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "basic" | "client_secret_basic" => Method::Basic,
            "post" | "client_secret_post" => Method::Post,
            _ => Method::None,
        }
    }
}

pub(crate) struct ClientAuth {
    pub client_id: String,
    pub secret: Option<Zeroizing<String>>,
    pub method: Method,
}

/// A form POST with the client's authentication (RFC 6749 §2.3.1: the ID and secret are
/// form-encoded before going into the Basic header).
pub(crate) async fn post_form(
    clients: &Clients,
    raw: &str,
    auth: &ClientAuth,
    params: &[(&str, &str)],
) -> Result<Reply, Failure> {
    let (c, url) = client(clients, raw).await?;
    let mut req = c.post(url).header(reqwest::header::ACCEPT, "application/json");
    // The serializer is not `Send`: built and dropped before any await.
    let body = {
        let mut form = url::form_urlencoded::Serializer::new(String::new());
        for (k, v) in params {
            form.append_pair(k, v);
        }
        match (auth.method, auth.secret.as_ref()) {
            (Method::Basic, Some(secret)) => {
                let enc = |s: &str| url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>();
                let pair = Zeroizing::new(format!("{}:{}", enc(&auth.client_id), enc(secret)));
                let header = Zeroizing::new(format!("Basic {}", STANDARD.encode(pair.as_bytes())));
                req = req.header(reqwest::header::AUTHORIZATION, header.as_str());
            }
            (Method::Post, Some(secret)) => {
                form.append_pair("client_id", &auth.client_id);
                form.append_pair("client_secret", secret);
            }
            _ => {
                form.append_pair("client_id", &auth.client_id);
            }
        }
        Zeroizing::new(form.finish())
    };
    read(sent(
        req.header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(body.to_string())
            .send()
            .await,
    )?)
    .await
}

/// What a token endpoint answered.
#[derive(Deserialize, Zeroize, ZeroizeOnDrop)]
pub(crate) struct TokenResponse {
    pub access_token: String,
    #[zeroize(skip)]
    pub token_type: Option<String>,
    #[zeroize(skip)]
    pub expires_in: Option<i64>,
    pub refresh_token: Option<String>,
    #[zeroize(skip)]
    pub scope: Option<String>,
    pub id_token: Option<String>,
}

pub(crate) enum TokenError {
    /// The endpoint answered with an OAuth error code (`invalid_grant`, …).
    Rejected(String),
    Failed(Failure),
}

/// Calls a token endpoint (RFC 6749 §5).
pub(crate) async fn token(
    clients: &Clients,
    endpoint: &str,
    auth: &ClientAuth,
    params: &[(&str, &str)],
) -> Result<TokenResponse, TokenError> {
    let reply = post_form(clients, endpoint, auth, params)
        .await
        .map_err(TokenError::Failed)?;
    if reply.status == 200 {
        let t: TokenResponse =
            serde_json::from_value(reply.body).map_err(|_| TokenError::Failed(Failure::InvalidResponse))?;
        let bearer = t
            .token_type
            .as_deref()
            .is_none_or(|k| k.eq_ignore_ascii_case("bearer"));
        if !bearer || t.access_token.is_empty() || t.access_token.len() > 8192 {
            return Err(TokenError::Failed(Failure::InvalidResponse));
        }
        return Ok(t);
    }
    match reply.body.get("error").and_then(Value::as_str) {
        Some(code) if (400..500).contains(&reply.status) => {
            Err(TokenError::Rejected(code.chars().take(60).collect()))
        }
        _ => Err(TokenError::Failed(Failure::Unreachable)),
    }
}

/// The secrets of a connection, sealed together.
#[derive(Serialize, Deserialize, Zeroize, ZeroizeOnDrop, Default)]
pub(crate) struct Secrets {
    pub access_token: String,
    pub refresh_token: Option<String>,
    /// A secret the MCP server's authorization server gave the client Bragnan registered.
    pub client_secret: Option<String>,
    /// The last ID token (ChatGPT), kept as OpenAI asks so the account can be recognized again.
    #[serde(default)]
    pub id_token: Option<String>,
}

/// Claims read from an ID token received directly from the token endpoint over TLS (OpenID
/// Connect Core §3.1.3.7 lets the client rely on TLS instead of the signature here). They only
/// name the account; they never sign anyone in.
pub(crate) fn id_token_account(id_token: &str) -> Option<String> {
    let payload = id_token.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .ok()?;
    let claims: Value = serde_json::from_slice(&bytes).ok()?;
    ["email", "preferred_username", "upn"]
        .iter()
        .filter_map(|k| claims.get(k).and_then(Value::as_str))
        .map(|s| s.trim().to_ascii_lowercase())
        .find(|s| s.contains('@') && (3..=254).contains(&s.len()))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;

    use super::*;

    #[test]
    fn id_tokens_name_the_account() {
        let tok = |claims: Value| {
            format!(
                "e30.{}.sig",
                URL_SAFE_NO_PAD.encode(serde_json::to_vec(&claims).unwrap())
            )
        };
        assert_eq!(
            id_token_account(&tok(serde_json::json!({"email": "Ada@Example.org"}))).as_deref(),
            Some("ada@example.org")
        );
        assert_eq!(
            id_token_account(&tok(serde_json::json!({"preferred_username": "bob@contoso.com"}))).as_deref(),
            Some("bob@contoso.com")
        );
        assert_eq!(id_token_account(&tok(serde_json::json!({"sub": "123"}))), None);
        assert_eq!(id_token_account("not a token"), None);
    }

    #[test]
    fn client_methods_parse() {
        assert_eq!(Method::parse("client_secret_basic"), Method::Basic);
        assert_eq!(Method::parse("client_secret_post"), Method::Post);
        assert_eq!(Method::parse("none"), Method::None);
        assert_eq!(Method::parse(Method::Basic.as_str()), Method::Basic);
    }
}

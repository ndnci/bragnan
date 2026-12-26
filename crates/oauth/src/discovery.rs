//! Finding how to sign in to an MCP server (MCP authorization, 2025-06-18 and later).
//!
//! 1. The server answers 401 with `WWW-Authenticate: Bearer resource_metadata="…"`, or its
//!    protected resource metadata is at the well-known address (RFC 9728).
//! 2. The metadata names the authorization server, whose own metadata is found at its
//!    well-known addresses (RFC 8414, then OpenID Connect discovery). Its issuer must match.
//! 3. It must support PKCE with S256; Bragnan then registers itself as a public client
//!    (RFC 7591), or, where nobody registers, names the address of the document that describes it
//!    (client ID metadata document, MCP authorization 2025-11-25), and asks for tokens for that
//!    resource only (RFC 8707).
//!
//! A server may answer without a sign-in and need one for some of its tools only: its protected
//! resource metadata says so.
//!
//! Servers from before protected resource metadata are tried at their own origin.

use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::http::{Method, get_json, post_json};
use crate::{Clients, Failure, scope_list};

/// How to sign in for one MCP server.
#[derive(Debug, Clone)]
pub struct AuthServer {
    pub issuer: String,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub registration_endpoint: Option<String>,
    /// It reads the document at a client's own address instead of registering it.
    pub client_documents: bool,
    pub revocation_endpoint: Option<String>,
    /// It always says who it is when the person comes back (RFC 9207).
    pub names_itself: bool,
    /// The protected resource tokens are asked for (RFC 8707).
    pub resource: String,
    pub scopes: Vec<String>,
}

/// The client Bragnan registered at an authorization server.
pub struct Registered {
    pub client_id: String,
    pub client_secret: Option<Zeroizing<String>>,
    pub(crate) method: Method,
}

/// A parameter of a `WWW-Authenticate: Bearer …` challenge.
fn challenge_param(header: &str, name: &str) -> Option<String> {
    let rest = header.trim();
    let rest = rest
        .strip_prefix("Bearer")
        .or_else(|| rest.strip_prefix("bearer"))?;
    let mut s = rest;
    while let Some(i) = s.find(name) {
        let before_ok = i == 0 || matches!(s.as_bytes()[i - 1], b' ' | b',');
        let after = &s[i + name.len()..];
        let after = after.trim_start();
        if before_ok && let Some(v) = after.strip_prefix('=') {
            let v = v.trim_start();
            return if let Some(q) = v.strip_prefix('"') {
                q.find('"').map(|end| q[..end].to_owned())
            } else {
                Some(v.split([',', ' ']).next().unwrap_or_default().to_owned())
            };
        }
        s = &s[i + name.len()..];
    }
    None
}

/// `https://h/a/b` → (`https://h`, `/a/b`); the path is empty for `/`.
fn split(url: &bragnan_net::Url) -> (String, String) {
    let origin = url.origin().ascii_serialization();
    let path = url.path().trim_end_matches('/').to_owned();
    (origin, path)
}

fn same_resource(a: &str, b: &str) -> bool {
    a.trim_end_matches('/') == b.trim_end_matches('/')
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .filter(|s| !s.is_empty() && s.len() <= 2000)
}

/// Longest wait for a server that already works to say whether it offers a sign-in too.
const OFFER_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// Whether a server that answers without a sign-in offers one that Bragnan can use.
pub async fn offered(clients: &Clients, server_url: &str) -> bool {
    tokio::time::timeout(OFFER_TIMEOUT, discover(clients, server_url))
        .await
        .is_ok_and(|found| found.is_ok_and(|s| s.can_register(clients)))
}

/// Finds the authorization server of an MCP server. `Failure::NotOAuth` when the server neither asks
/// for a sign-in nor announces one, or does not say how.
pub async fn discover(clients: &Clients, server_url: &str) -> Result<AuthServer, Failure> {
    let (url, _) = clients.checked(server_url)?;
    let probe = post_json(
        clients,
        server_url,
        &json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "Bragnan", "version": env!("CARGO_PKG_VERSION") }
            }
        }),
        "application/json, text/event-stream",
    )
    .await?;
    // It answers without a sign-in: only its metadata can say that it offers one.
    // One of the revision 2026-07-28 has no handshake, and refuses this one with 400.
    let open = (200..300).contains(&probe.status) || probe.status == 400;
    if probe.status != 401 && !open {
        return Err(Failure::NotOAuth);
    }
    let header = probe.www_authenticate.unwrap_or_default();
    let (origin, path) = split(&url);

    // Protected resource metadata: announced, or at the well-known addresses.
    let mut candidates: Vec<String> = Vec::new();
    if let Some(u) = challenge_param(&header, "resource_metadata") {
        candidates.push(u);
    }
    if !path.is_empty() {
        candidates.push(format!("{origin}/.well-known/oauth-protected-resource{path}"));
    }
    candidates.push(format!("{origin}/.well-known/oauth-protected-resource"));
    let mut prm: Option<Value> = None;
    for c in candidates {
        if let Ok(r) = get_json(clients, &c).await
            && r.status == 200
            && r.body.get("authorization_servers").is_some_and(Value::is_array)
        {
            prm = Some(r.body);
            break;
        }
    }

    let (issuer, resource, mut scopes, legacy) = match &prm {
        Some(m) => {
            let resource = text(m, "resource").unwrap_or_else(|| server_url.to_owned());
            // The metadata must describe this server (RFC 9728 §3.3), at least its origin.
            let ok = same_resource(&resource, server_url)
                || bragnan_net::Url::parse(&resource)
                    .is_ok_and(|r| r.origin().ascii_serialization() == origin);
            if !ok {
                return Err(Failure::InvalidResponse);
            }
            let issuer = m["authorization_servers"]
                .as_array()
                .and_then(|a| a.first())
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or(Failure::NotOAuth)?;
            let scopes = m
                .get("scopes_supported")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .take(50)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            (issuer, resource, scopes, false)
        }
        None if open => return Err(Failure::NotOAuth),
        None => (origin.clone(), server_url.to_owned(), Vec::new(), true),
    };
    if let Some(s) = challenge_param(&header, "scope") {
        scopes = scope_list(&s);
    }

    // Authorization server metadata.
    let (iurl, _) = clients.checked(&issuer)?;
    let (iorigin, ipath) = split(&iurl);
    let mut meta_urls = vec![
        format!("{iorigin}/.well-known/oauth-authorization-server{ipath}"),
        format!("{iorigin}/.well-known/openid-configuration{ipath}"),
    ];
    if !ipath.is_empty() {
        meta_urls.push(format!("{iorigin}{ipath}/.well-known/openid-configuration"));
    }
    let mut meta: Option<Value> = None;
    for m in meta_urls {
        if let Ok(r) = get_json(clients, &m).await
            && r.status == 200
            && r.body.is_object()
        {
            meta = Some(r.body);
            break;
        }
    }
    let meta = meta.ok_or(Failure::NotOAuth)?;
    let announced = text(&meta, "issuer").ok_or(Failure::InvalidResponse)?;
    let issuer_ok = if legacy {
        bragnan_net::Url::parse(&announced).is_ok_and(|u| u.origin().ascii_serialization() == origin)
    } else {
        same_resource(&announced, &issuer)
    };
    if !issuer_ok {
        return Err(Failure::InvalidResponse);
    }
    let pkce = meta
        .get("code_challenge_methods_supported")
        .and_then(Value::as_array)
        .is_some_and(|a| a.iter().any(|m| m.as_str() == Some("S256")));
    if !pkce {
        return Err(Failure::NoPkce);
    }
    let endpoint = |key: &str| -> Result<Option<String>, Failure> {
        match text(&meta, key) {
            Some(u) => {
                clients.checked(&u)?;
                Ok(Some(u))
            }
            None => Ok(None),
        }
    };
    let says = |key: &str| meta.get(key).and_then(Value::as_bool).unwrap_or(false);
    Ok(AuthServer {
        names_itself: says("authorization_response_iss_parameter_supported"),
        issuer: announced,
        authorization_endpoint: endpoint("authorization_endpoint")?.ok_or(Failure::InvalidResponse)?,
        token_endpoint: endpoint("token_endpoint")?.ok_or(Failure::InvalidResponse)?,
        registration_endpoint: endpoint("registration_endpoint")?,
        client_documents: says("client_id_metadata_document_supported"),
        revocation_endpoint: endpoint("revocation_endpoint")?,
        resource,
        scopes,
    })
}

impl AuthServer {
    fn can_register(&self, clients: &Clients) -> bool {
        self.registration_endpoint.is_some() || (self.client_documents && clients.client_document().is_some())
    }
}

/// The document that describes Bragnan to authorization servers that read it at its own address, served
/// at [`crate::CLIENT_PATH`]. `None` for an instance that has no public `https` address.
pub fn client_document(clients: &Clients) -> Option<Value> {
    let id = clients.client_document()?;
    Some(json!({
        "client_id": id,
        "client_name": "Bragnan",
        "client_uri": clients.redirect_uri.strip_suffix(crate::CALLBACK_PATH),
        "redirect_uris": [clients.redirect_uri],
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
        "application_type": "web",
    }))
}

/// Registers Bragnan as a client of the authorization server (RFC 7591), asking to be a public
/// client; a server that insists on a secret gets to keep it in the sealed connection. A server that
/// registers nobody is given the address of Bragnan's document: registering comes first because it also
/// works for an instance that the internet cannot reach.
pub async fn register(clients: &Clients, server: &AuthServer) -> Result<Registered, Failure> {
    let Some(endpoint) = server.registration_endpoint.as_deref() else {
        let client_id = clients
            .client_document()
            .filter(|_| server.client_documents)
            .ok_or(Failure::NoRegistration)?;
        return Ok(Registered {
            client_id,
            client_secret: None,
            method: Method::None,
        });
    };
    let local = bragnan_net::Url::parse(&clients.redirect_uri)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .is_some_and(|h| matches!(h.as_str(), "localhost" | "127.0.0.1" | "[::1]"));
    let mut body = json!({
        "client_name": "Bragnan",
        "redirect_uris": [clients.redirect_uri],
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
        "application_type": if local { "native" } else { "web" },
    });
    if !server.scopes.is_empty() {
        body["scope"] = json!(server.scopes.join(" "));
    }
    let reply = post_json(clients, endpoint, &body, "application/json").await?;
    if !(200..300).contains(&reply.status) {
        return Err(match reply.body.get("error").and_then(Value::as_str) {
            Some(code) => Failure::Refused(code.chars().take(60).collect()),
            None => Failure::NoRegistration,
        });
    }
    let client_id = text(&reply.body, "client_id")
        .filter(|s| s.len() <= 500)
        .ok_or(Failure::InvalidResponse)?;
    let client_secret = text(&reply.body, "client_secret").map(Zeroizing::new);
    let method = match (
        reply
            .body
            .get("token_endpoint_auth_method")
            .and_then(Value::as_str),
        &client_secret,
    ) {
        (Some(m), Some(_)) => Method::parse(m),
        (None, Some(_)) => Method::Basic,
        _ => Method::None,
    };
    Ok(Registered {
        client_id,
        client_secret,
        method,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn challenges_are_read() {
        let h = r#"Bearer error="invalid_token", resource_metadata="https://mcp.example.org/.well-known/oauth-protected-resource/mcp", scope="notes:read notes:write""#;
        assert_eq!(
            challenge_param(h, "resource_metadata").as_deref(),
            Some("https://mcp.example.org/.well-known/oauth-protected-resource/mcp")
        );
        assert_eq!(
            challenge_param(h, "scope").as_deref(),
            Some("notes:read notes:write")
        );
        assert_eq!(challenge_param("Bearer realm=x", "scope"), None);
        assert_eq!(
            challenge_param("Basic resource_metadata=\"x\"", "resource_metadata"),
            None
        );
        // A parameter whose name ends like another is not mistaken for it.
        assert_eq!(
            challenge_param(r#"Bearer xscope="a", scope="b""#, "scope").as_deref(),
            Some("b")
        );
    }

    #[test]
    fn resources_compare_without_trailing_slash() {
        assert!(same_resource("https://a/mcp/", "https://a/mcp"));
        assert!(!same_resource("https://a/mcp", "https://a/other"));
    }
}

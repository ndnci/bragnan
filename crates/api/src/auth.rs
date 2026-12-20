//! Request authentication: session cookie (web, with CSRF double-submit) or bearer token
//! (mobile, extension, CLI, or an API token `bgk_…`). Unsafe methods authenticated by cookie must
//! carry `x-csrf-token`.

use std::net::SocketAddr;

use axum::{
    extract::{ConnectInfo, FromRequestParts, MatchedPath},
    http::request::Parts,
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use bragnan_core::{Error, ErrorKind, token};
use bragnan_identity::{AuthContext, IssuedSession, SessionMeta, api_tokens};
use http::{Method, header};

use crate::{access, error::ApiError, state::AppState};

pub const SESSION_COOKIE: &str = "bragnan_session";
pub const CSRF_COOKIE: &str = "bragnan_csrf";
pub const CSRF_HEADER: &str = "x-csrf-token";

/// Where API tokens are refused: account security, sign-in, the vault and administration. These
/// need the person themselves (web app or a paired device), so a leaked token cannot lock them
/// out, read their secrets or take over the instance.
const TOKEN_FORBIDDEN: &[&str] = &[
    "/auth/",
    "/me/password",
    "/me/two-factor",
    "/me/passkeys",
    "/me/identities",
    "/me/pairings",
    "/me/tokens",
    "/me/invitations",
    "/vault",
    "/apis",
    "/mcp/servers",
    "/oauth",
    "/mail/accounts/oauth",
    "/admin",
    "/setup",
];

fn token_allowed(path: &str, method: &Method, access: api_tokens::Access) -> Result<(), ApiError> {
    let path = path.strip_prefix("/api/v1").unwrap_or(path);
    // The live view of a run's browser shows and drives pages a person may be signed in to.
    let live_browser = path.starts_with("/runs/") && path.split('/').nth(3) == Some("browser");
    let forbidden = live_browser
        || TOKEN_FORBIDDEN
            .iter()
            .any(|p| path == p.trim_end_matches('/') || path.starts_with(p));
    if forbidden {
        return Err(Error::new(ErrorKind::Forbidden, "API tokens cannot be used here.").into());
    }
    if access == api_tokens::Access::Read && !matches!(*method, Method::GET | Method::HEAD) {
        return Err(Error::new(ErrorKind::Forbidden, "This API token can only read.").into());
    }
    Ok(())
}

/// Extractor for authenticated requests, refused when the role of the person does not allow the
/// address they call ([`crate::access`]).
pub struct Authed(pub AuthContext);

impl FromRequestParts<AppState> for Authed {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let ctx = signed_in(parts, state).await?;
        let template = parts
            .extensions
            .get::<MatchedPath>()
            .ok_or_else(Error::forbidden)?;
        access::needs(&parts.method, template.as_str()).check(ctx.capabilities)?;
        Ok(Authed(ctx))
    }
}

async fn signed_in(parts: &Parts, state: &AppState) -> Result<AuthContext, ApiError> {
    if let Some(bearer) = parts
        .headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
    {
        let bearer = bearer.trim();
        if bearer.starts_with(api_tokens::PREFIX) {
            let Some((ctx, access)) = api_tokens::authenticate(&state.db, bearer).await? else {
                return Err(Error::unauthenticated().into());
            };
            token_allowed(parts.uri.path(), &parts.method, access)?;
            return Ok(ctx);
        }
        return match bragnan_identity::session::authenticate(&state.db, bearer).await? {
            Some(ctx) => Ok(ctx),
            None => Err(Error::unauthenticated().into()),
        };
    }
    let jar = CookieJar::from_headers(&parts.headers);
    let Some(session) = jar.get(SESSION_COOKIE).map(|c| c.value().to_owned()) else {
        return Err(Error::unauthenticated().into());
    };
    if !matches!(parts.method, Method::GET | Method::HEAD | Method::OPTIONS) {
        let cookie = jar
            .get(CSRF_COOKIE)
            .map(|c| c.value().to_owned())
            .unwrap_or_default();
        let header = parts
            .headers
            .get(CSRF_HEADER)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default();
        if cookie.is_empty() || !token::ct_eq(cookie.as_bytes(), header.as_bytes()) {
            return Err(Error::new(ErrorKind::Forbidden, "Missing or invalid CSRF token.").into());
        }
    }
    match bragnan_identity::session::authenticate(&state.db, &session).await? {
        Some(ctx) => Ok(ctx),
        None => Err(Error::unauthenticated().into()),
    }
}

/// Client metadata used for sessions and audit entries.
pub struct ClientMeta(pub SessionMeta);

/// The client address in an `X-Forwarded-For` chain. Each proxy appends the address it received
/// the request from, so entries on the left may be forged by the client: the rightmost public
/// address is the one the first proxy saw. Addresses on private networks are the proxies
/// themselves; when every entry is private (a LAN deployment), the leftmost one is used.
pub fn forwarded_client(header: &str) -> Option<String> {
    let ips: Vec<std::net::IpAddr> = header.split(',').filter_map(|s| s.trim().parse().ok()).collect();
    let internal = |ip: &std::net::IpAddr| match ip {
        std::net::IpAddr::V4(v4) => v4.is_private() || v4.is_loopback() || v4.is_link_local(),
        std::net::IpAddr::V6(v6) => v6.is_loopback() || v6.is_unique_local() || v6.is_unicast_link_local(),
    };
    ips.iter()
        .rev()
        .find(|ip| !internal(ip))
        .or_else(|| ips.first())
        .map(ToString::to_string)
}

impl FromRequestParts<AppState> for ClientMeta {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let peer = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|c| c.0.ip().to_string());
        let forwarded = state
            .cfg
            .trust_proxy_headers
            .then(|| {
                parts
                    .headers
                    .get("x-forwarded-for")
                    .and_then(|v| v.to_str().ok())
                    .and_then(forwarded_client)
            })
            .flatten();
        let header_str = |name: header::HeaderName| {
            parts
                .headers
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned)
        };
        Ok(ClientMeta(SessionMeta {
            device_name: parts
                .headers
                .get("x-bragnan-device")
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned),
            user_agent: header_str(header::USER_AGENT),
            ip: forwarded.or(peer),
            request_id: parts
                .headers
                .get("x-request-id")
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned),
        }))
    }
}

/// Builds the session + CSRF cookies for a freshly issued web session.
pub fn session_cookies(jar: CookieJar, session: &IssuedSession, secure: bool) -> CookieJar {
    let max_age = session.expires_at - time::OffsetDateTime::now_utc();
    let session_cookie = Cookie::build((SESSION_COOKIE, session.token.expose().clone()))
        .http_only(true)
        .secure(secure)
        .same_site(SameSite::Lax)
        .path("/")
        .max_age(max_age)
        .build();
    let csrf = token::issue("");
    let csrf_cookie = Cookie::build((CSRF_COOKIE, csrf.plaintext.expose().clone()))
        .http_only(false)
        .secure(secure)
        .same_site(SameSite::Strict)
        .path("/")
        .max_age(max_age)
        .build();
    jar.add(session_cookie).add(csrf_cookie)
}

pub fn clear_cookies(jar: CookieJar) -> CookieJar {
    jar.remove(Cookie::build(SESSION_COOKIE).path("/").build())
        .remove(Cookie::build(CSRF_COOKIE).path("/").build())
}

/// Rate-limit key: client ip + action.
pub fn limit_key(meta: &SessionMeta, action: &str) -> String {
    format!("{}|{action}", meta.ip.as_deref().unwrap_or("unknown"))
}

#[cfg(test)]
mod tests {
    use super::forwarded_client;

    #[test]
    fn forwarded_client_ignores_forged_entries() {
        // A client sent its own header; the proxy appended the real address.
        assert_eq!(
            forwarded_client("1.2.3.4, 203.0.113.9").as_deref(),
            Some("203.0.113.9")
        );
        // Two proxies on the private network: the public address before them.
        assert_eq!(
            forwarded_client("6.6.6.6, 203.0.113.9, 172.18.0.3").as_deref(),
            Some("203.0.113.9")
        );
        assert_eq!(
            forwarded_client("2001:db8::1, fd00::2").as_deref(),
            Some("2001:db8::1")
        );
        // Everyone on the LAN.
        assert_eq!(
            forwarded_client("192.168.1.5, 172.18.0.3").as_deref(),
            Some("192.168.1.5")
        );
        assert_eq!(forwarded_client("garbage, , nope"), None);
    }
}

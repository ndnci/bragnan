//! Request authentication: session cookie (web, with CSRF double-submit) or bearer token
//! (mobile, extension, CLI). Unsafe methods authenticated by cookie must carry `x-csrf-token`.

use std::net::SocketAddr;

use axum::{
    extract::{ConnectInfo, FromRequestParts},
    http::request::Parts,
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use bragnan_core::{Error, ErrorKind, token};
use bragnan_identity::{AuthContext, IssuedSession, SessionMeta};
use http::{Method, header};

use crate::{error::ApiError, state::AppState};

pub const SESSION_COOKIE: &str = "bragnan_session";
pub const CSRF_COOKIE: &str = "bragnan_csrf";
pub const CSRF_HEADER: &str = "x-csrf-token";

/// Extractor for authenticated requests.
pub struct Authed(pub AuthContext);

impl FromRequestParts<AppState> for Authed {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        if let Some(bearer) = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
        {
            return match bragnan_identity::session::authenticate(&state.db, bearer.trim()).await? {
                Some(ctx) => Ok(Authed(ctx)),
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
            Some(ctx) => Ok(Authed(ctx)),
            None => Err(Error::unauthenticated().into()),
        }
    }
}

/// Client metadata used for sessions and audit entries.
pub struct ClientMeta(pub SessionMeta);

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
                    .and_then(|v| v.split(',').next())
                    .map(|s| s.trim().to_owned())
                    .filter(|s| s.parse::<std::net::IpAddr>().is_ok())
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

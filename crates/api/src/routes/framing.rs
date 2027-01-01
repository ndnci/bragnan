//! Whether a site lets other pages show it, for a widget that holds one (ADR-0295). A browser says nothing of it: the
//! frame stays empty, and nobody knows why.

use std::time::Duration;

use axum::{
    Json,
    extract::{Query, State},
    http::header::{CONTENT_SECURITY_POLICY, HeaderMap, X_FRAME_OPTIONS},
};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_net::{Policy, download};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

/// The feature that lets a page hold sites and code (ADR-0157).
pub const FEATURE: &str = "page_embeds";
const TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Deserialize, IntoParams)]
pub struct Asked {
    /// The address of the site.
    pub url: String,
}

#[derive(Serialize, ToSchema)]
pub struct Framing {
    /// False: the site refuses. Missing: it did not answer the server, which reads neither a network at home nor an address
    /// without HTTPS.
    pub allowed: Option<bool>,
}

#[utoipa::path(get, operation_id = "getFraming", path = "/api/v1/framing", tag = "pages", params(Asked),
    description = "Whether a site lets a page of this instance show it. Only what it answers about that is read.",
    responses((status = 200, body = Framing), (status = 403, body = Problem), (status = 429, body = Problem)))]
pub async fn get(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(asked): Query<Asked>,
) -> ApiResult<Json<Framing>> {
    if !state.cfg.features.has(FEATURE) {
        return Err(Error::new(
            ErrorKind::Forbidden,
            "Sites and code on pages are turned off on this instance.",
        )
        .into());
    }
    if !state.app_call_limiter.check(&format!("framing|{}", ctx.user_id)) {
        return Err(Error::new(
            ErrorKind::RateLimited,
            "Too many sites asked at once. Try again in a minute.",
        )
        .into());
    }
    // What follows a # never leaves a browser either.
    let address = asked.url.split('#').next().unwrap_or_default();
    let allowed = match download::fetch(address, Policy::PublicOnly, TIMEOUT).await {
        Ok(answer) if answer.status().is_success() => Some(allows(answer.headers())),
        _ => None,
    };
    Ok(Json(Framing { allowed }))
}

/// What a site says to browsers of the pages around it. A list of addresses never has the one of somebody's own instance.
fn allows(headers: &HeaderMap) -> bool {
    let mut listed = headers
        .get_all(CONTENT_SECURITY_POLICY)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|policy| policy.split([';', ',']))
        .filter_map(|rule| {
            let mut words = rule.split_ascii_whitespace();
            words
                .next()
                .is_some_and(|name| name.eq_ignore_ascii_case("frame-ancestors"))
                .then(|| words.any(|w| matches!(w, "*" | "https:")))
        })
        .peekable();
    // Browsers that read this rule leave the older one aside.
    if listed.peek().is_some() {
        return listed.all(|open| open);
    }
    !headers.get_all(X_FRAME_OPTIONS).iter().any(|v| {
        v.to_str()
            .is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "deny" | "sameorigin"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::{HeaderName, HeaderValue};

    fn said(all: &[(HeaderName, &'static str)]) -> bool {
        let mut headers = HeaderMap::new();
        for (name, value) in all {
            headers.append(name, HeaderValue::from_static(value));
        }
        allows(&headers)
    }

    #[test]
    fn a_site_says_who_may_show_it() {
        let csp = CONTENT_SECURITY_POLICY;
        assert!(said(&[]));
        assert!(said(&[(csp.clone(), "default-src 'self'")]));
        assert!(!said(&[(X_FRAME_OPTIONS, "SAMEORIGIN")]));
        assert!(!said(&[(X_FRAME_OPTIONS, "deny")]));
        assert!(!said(&[(csp.clone(), "default-src *; frame-ancestors 'self'")]));
        assert!(!said(&[(csp.clone(), "frame-ancestors 'none'")]));
        assert!(!said(&[(csp.clone(), "frame-ancestors https://partner.example")]));
        assert!(said(&[
            (csp.clone(), "Frame-Ancestors *"),
            (X_FRAME_OPTIONS, "DENY")
        ]));
        // Two policies: both have to let it.
        assert!(!said(&[
            (csp.clone(), "frame-ancestors *"),
            (csp, "frame-ancestors 'self'")
        ]));
    }
}

//! Requests to the platform: one origin, one secret header, JSON both ways.

use std::time::Duration;

use bragnan_core::redact::Secret;
use bragnan_net::{
    NetError, Policy, Url,
    reqwest::{Method, header::HeaderValue},
};
use serde_json::Value;

use crate::{Error, Result};

const TIMEOUT: Duration = Duration::from_secs(20);
/// Answers are small; anything larger is not read further.
const MAX_BYTES: usize = 4 * 1024 * 1024;

/// The origin of the address an administrator typed (`https://host[:port]`), without its path:
/// the address of any page of the dashboard works.
pub fn check_address(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.len() > 300 {
        return None;
    }
    // The dashboard's pages may carry a fragment, which the guard refuses.
    let url = bragnan_net::validate_url(raw.split('#').next()?).ok()?;
    Some(url.origin().ascii_serialization())
}

pub(crate) enum Auth {
    /// `Authorization: Bearer …`
    Bearer,
    /// `x-api-key: …`
    ApiKey,
}

pub(crate) struct Http {
    base: Url,
    auth: Auth,
    token: Secret<String>,
}

pub(crate) struct Answer {
    pub status: u16,
    pub body: Value,
}

impl Http {
    pub fn new(address: &str, auth: Auth, token: Secret<String>) -> Result<Self> {
        let origin = check_address(address).ok_or(Error::Unreachable)?;
        Ok(Self {
            base: Url::parse(&origin).map_err(|_| Error::Unreachable)?,
            auth,
            token,
        })
    }

    /// `path` is made of segments, so an id can never reach another endpoint.
    pub async fn send(
        &self,
        method: Method,
        path: &[&str],
        query: &[(&str, &str)],
        body: Option<&Value>,
    ) -> Result<Answer> {
        let mut url = self.base.clone();
        url.path_segments_mut()
            .map_err(|()| Error::Unreachable)?
            .clear()
            .extend(path);
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query);
        }
        // The administrator typed this address for this platform, which is often on the same
        // machine: private addresses are allowed for it alone, metadata services never are.
        if url.scheme() == "http" {
            let addresses = bragnan_net::resolve_checked(&url, Policy::AllowPrivate)
                .await
                .map_err(guard)?;
            if addresses.iter().any(|a| !bragnan_net::is_non_public(a.ip())) {
                return Err(Error::HttpsRequired);
            }
        }
        let client = bragnan_net::client_for(&url, Policy::AllowPrivate, TIMEOUT)
            .await
            .map_err(guard)?;
        let (name, value) = match self.auth {
            Auth::Bearer => ("authorization", format!("Bearer {}", self.token.expose())),
            Auth::ApiKey => ("x-api-key", self.token.expose().clone()),
        };
        let mut value = HeaderValue::from_str(&value).map_err(|_| Error::Unauthorized)?;
        value.set_sensitive(true);
        let mut req = client
            .request(method.clone(), url)
            .header(name, value)
            .header("accept", "application/json");
        if let Some(body) = body {
            req = req.json(body);
        }
        let mut res = req.send().await.map_err(|_| Error::Unreachable)?;
        let status = res.status().as_u16();
        let mut bytes = Vec::new();
        while let Some(chunk) = res.chunk().await.map_err(|_| Error::Unreachable)? {
            if bytes.len() + chunk.len() > MAX_BYTES {
                return Err(Error::Unexpected);
            }
            bytes.extend_from_slice(&chunk);
        }
        tracing::debug!(%method, path = path.join("/"), status, "platform request");
        if (300..400).contains(&status) {
            return Err(Error::Redirected);
        }
        Ok(Answer {
            status,
            body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        })
    }
}

fn guard(e: NetError) -> Error {
    match e {
        NetError::HttpsRequired => Error::HttpsRequired,
        _ => Error::Unreachable,
    }
}

/// The error of a status no platform gives a special meaning to.
pub(crate) fn by_status(status: u16) -> Error {
    match status {
        401 => Error::Unauthorized,
        403 => Error::Forbidden,
        404 => Error::NotFound,
        400 | 405 | 409 | 422 | 429 => Error::Refused,
        502..=504 => Error::Unreachable,
        _ => Error::Unexpected,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_reduced_to_its_origin() {
        let ok = |s: &str| check_address(s);
        assert_eq!(
            ok(" https://Coolify.example.org/project/x?tab=1#top ").as_deref(),
            Some("https://coolify.example.org")
        );
        assert_eq!(
            ok("http://172.17.0.1:8000").as_deref(),
            Some("http://172.17.0.1:8000")
        );
        for bad in [
            "",
            "coolify.example.org",
            "ftp://x",
            "https://user:pw@x",
            "file:///etc/passwd",
        ] {
            assert_eq!(ok(bad), None, "{bad}");
        }
    }
}

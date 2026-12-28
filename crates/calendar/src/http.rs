//! Outgoing requests to calendar services, all through the egress guard: public HTTPS, or an
//! origin the administrator allowed on a private network. Redirects are never followed by the
//! client; the CalDAV discovery follows a few itself, checking every new address.

use std::time::Duration;

use bragnan_net::reqwest::{self, Method};
use bragnan_net::way_out::{Out, client_by};
use bragnan_net::{NetError, Policy, Url};
use futures_util::StreamExt;

use crate::{Failure, Settings};

const TIMEOUT: Duration = Duration::from_secs(60);

pub(crate) struct Response {
    pub status: u16,
    pub headers: reqwest::header::HeaderMap,
    pub body: Vec<u8>,
}

impl Response {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn header(&self, name: &str) -> Option<String> {
        self.headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned)
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn json(&self) -> Result<serde_json::Value, Failure> {
        serde_json::from_slice(&self.body).map_err(|_| Failure::Protocol)
    }
}

/// Checks an address against the guard's rules without any request.
pub(crate) fn checked(settings: &Settings, raw: &str) -> Result<(Url, Policy), Failure> {
    let url = bragnan_net::validate_url(raw).map_err(|_| Failure::NotAllowed)?;
    let origin = url.origin().ascii_serialization();
    let policy = if settings.private_origins.contains(&origin) {
        Policy::AllowPrivate
    } else {
        Policy::PublicOnly
    };
    if policy == Policy::PublicOnly && url.scheme() != "https" {
        return Err(Failure::NotAllowed);
    }
    Ok((url, policy))
}

pub(crate) struct Request<'a> {
    pub method: Method,
    pub url: &'a str,
    pub headers: Vec<(&'static str, String)>,
    pub body: Option<Vec<u8>>,
    /// Larger answers are refused.
    pub limit: usize,
}

impl<'a> Request<'a> {
    pub fn new(method: Method, url: &'a str) -> Self {
        Request {
            method,
            url,
            headers: Vec::new(),
            body: None,
            limit: 4 * 1024 * 1024,
        }
    }

    pub fn header(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.headers.push((name, value.into()));
        self
    }

    pub fn body(mut self, content_type: &str, body: impl Into<Vec<u8>>) -> Self {
        self.headers.push(("content-type", content_type.to_owned()));
        self.body = Some(body.into());
        self
    }

    pub fn limit(mut self, limit: usize) -> Self {
        self.limit = limit;
        self
    }
}

pub(crate) fn method(name: &str) -> Method {
    Method::from_bytes(name.as_bytes()).unwrap_or(Method::GET)
}

pub(crate) async fn send(settings: &Settings, req: Request<'_>) -> Result<Response, Failure> {
    let (url, policy) = checked(settings, req.url)?;
    let out = settings.out.as_ref();
    let client = client_by(&url, policy, TIMEOUT, out).await.map_err(|e| match e {
        NetError::Unresolvable | NetError::Client => Failure::Unreachable,
        NetError::WayOut(_) => Failure::WayOut,
        _ => Failure::NotAllowed,
    })?;
    let mut b = client.request(req.method, url);
    for (k, v) in req.headers {
        b = b.header(k, v);
    }
    if let Some(body) = req.body {
        b = b.body(body);
    }
    let res = b.send().await.map_err(|_| match out.and_then(Out::why) {
        Some(why) => {
            tracing::info!(%why, "the way out of a calendar let nothing through");
            Failure::WayOut
        }
        None => Failure::Unreachable,
    })?;
    let status = res.status().as_u16();
    let headers = res.headers().clone();
    if res.content_length().is_some_and(|n| n as usize > req.limit) {
        return Err(Failure::TooLarge);
    }
    let mut body = Vec::new();
    let mut stream = res.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| Failure::Unreachable)?;
        if body.len() + chunk.len() > req.limit {
            return Err(Failure::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(Response {
        status,
        headers,
        body,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use bragnan_net::way_out::{Failure as Why, Sites};

    #[tokio::test]
    async fn a_way_out_that_lets_nothing_through_is_said() {
        // An address of the internet kept for examples: nobody answers there.
        let url = "https://93.184.216.34/dav";
        let settings = |sites: Sites| Settings {
            out: Some(Out::closed(Why::DeviceOff, sites)),
            ..Settings::default()
        };
        let sent = send(&settings(Sites::All), Request::new(Method::GET, url)).await;
        assert_eq!(sent.err(), Some(Failure::WayOut));
    }
}

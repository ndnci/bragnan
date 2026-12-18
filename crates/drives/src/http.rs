//! Requests to drives: through the egress guard (one client per host, its checked addresses
//! pinned), no redirects followed by themselves, bounded answers, errors without secrets.

use std::time::Duration;

use bragnan_net::{Policy, Url, reqwest};
use bragnan_storage::{ByteStream, Staged};
use futures_util::{StreamExt, TryStreamExt};
use serde_json::Value;

use crate::DriveError;

/// Long enough for a large file to go through.
const TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// JSON and XML answers are small; larger ones are refused.
pub(crate) const MAX_ANSWER: usize = 8 * 1024 * 1024;

pub(crate) struct Http {
    pub base: Url,
    pub client: reqwest::Client,
    pub policy: Policy,
}

/// The policy for a service's API address from the configuration: private (loopback) addresses
/// only for an API on HTTP, which the configuration accepts on loopback outside production
/// (tests and local stand-ins). Otherwise public HTTPS only.
pub(crate) fn api_policy(url: &str) -> Policy {
    if url.starts_with("http://") {
        Policy::AllowPrivate
    } else {
        Policy::PublicOnly
    }
}

/// The policy for an address a person gave (WebDAV, S3): public HTTPS only, unless an instance
/// administrator allowed a private network for this drive.
pub(crate) fn user_policy(allow_private: bool) -> Policy {
    if allow_private {
        Policy::AllowPrivate
    } else {
        Policy::PublicOnly
    }
}

impl Http {
    pub async fn new(base: &str, policy: Policy) -> Result<Self, DriveError> {
        let base = bragnan_net::validate_url(base).map_err(|_| DriveError::NotAllowed)?;
        let client = bragnan_net::client_for(&base, policy, TIMEOUT)
            .await
            .map_err(|_| DriveError::NotAllowed)?;
        Ok(Http { base, client, policy })
    }

    /// The base followed by `rest` (already encoded).
    pub fn url(&self, rest: &str) -> String {
        format!("{}{rest}", self.base.as_str().trim_end_matches('/'))
    }

    /// Whether `url` is on the same scheme, host and port as the base (a server-given address).
    pub fn same_origin(&self, url: &str) -> bool {
        Url::parse(url).is_ok_and(|u| u.origin() == self.base.origin())
    }

    pub async fn send(&self, req: reqwest::RequestBuilder) -> Result<reqwest::Response, DriveError> {
        req.send().await.map_err(|e| {
            DriveError::Unavailable(if e.is_timeout() {
                "timeout".into()
            } else {
                "connection failed".into()
            })
        })
    }
}

/// Fetches a server-given address on another host (a pre-authenticated download), through the
/// guard, without credentials.
pub(crate) async fn get_elsewhere(url: &str, policy: Policy) -> Result<reqwest::Response, DriveError> {
    let u = bragnan_net::validate_url(url).map_err(|_| DriveError::Invalid)?;
    let client = bragnan_net::client_for(&u, policy, TIMEOUT)
        .await
        .map_err(|_| DriveError::NotAllowed)?;
    let res = client
        .get(u)
        .send()
        .await
        .map_err(|_| DriveError::Unavailable("connection failed".into()))?;
    if !res.status().is_success() {
        return Err(status_error(res.status().as_u16()));
    }
    Ok(res)
}

/// The usual meaning of an error status.
pub(crate) fn status_error(status: u16) -> DriveError {
    match status {
        404 | 410 => DriveError::NotFound,
        413 => DriveError::TooLarge,
        429 | 500..=599 => DriveError::Unavailable(status.to_string()),
        s => DriveError::Refused(s.to_string()),
    }
}

/// Reads a whole answer, refusing more than `limit` bytes.
pub(crate) async fn bytes(res: reqwest::Response, limit: usize) -> Result<Vec<u8>, DriveError> {
    let mut out = Vec::new();
    let mut stream = res.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| DriveError::Unavailable("answer interrupted".into()))?;
        if out.len() + chunk.len() > limit {
            return Err(DriveError::Invalid);
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

pub(crate) async fn json(res: reqwest::Response) -> Result<Value, DriveError> {
    serde_json::from_slice(&bytes(res, MAX_ANSWER).await?).map_err(|_| DriveError::Invalid)
}

pub(crate) async fn text(res: reqwest::Response) -> Result<String, DriveError> {
    String::from_utf8(bytes(res, MAX_ANSWER).await?).map_err(|_| DriveError::Invalid)
}

/// An answer's body as a stream.
pub(crate) fn stream(res: reqwest::Response) -> ByteStream {
    Box::pin(res.bytes_stream().map_err(std::io::Error::other))
}

/// A staged file as a request body.
pub(crate) async fn file_body(staged: &Staged) -> Result<reqwest::Body, DriveError> {
    let file = tokio::fs::File::open(&staged.path)
        .await
        .map_err(|_| DriveError::Unavailable("staged file".into()))?;
    Ok(reqwest::Body::wrap_stream(tokio_util::io::ReaderStream::new(
        file,
    )))
}

/// The size an answer announces.
pub(crate) fn content_length(res: &reqwest::Response) -> Option<i64> {
    res.headers()
        .get(reqwest::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
}

/// Percent-encodes one path segment.
pub(crate) fn segment(s: &str) -> String {
    percent_encoding::utf8_percent_encode(s, SEGMENT).to_string()
}

/// Percent-encodes a `/`-separated path, segment by segment.
pub(crate) fn path(p: &str) -> String {
    p.split('/').map(segment).collect::<Vec<_>>().join("/")
}

/// Everything but unreserved characters (RFC 3986).
const SEGMENT: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_encoded_by_segment() {
        assert_eq!(path("a b/c#d?.txt"), "a%20b/c%23d%3F.txt");
        assert_eq!(segment("été"), "%C3%A9t%C3%A9");
        assert_eq!(status_error(404), DriveError::NotFound);
        assert!(matches!(status_error(503), DriveError::Unavailable(_)));
    }
}

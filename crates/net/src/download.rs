//! Opening a file at a pinned address (model files of the voice service and of memory search):
//! every redirect goes through the egress guard again, and the size is known beforehand.
//! The caller checks the bytes against their SHA-256.

use std::time::Duration;

use crate::way_out::{Out, client_by};
use crate::{NetError, Policy, validate_url};

/// Redirects followed (the file hosts send one to their CDN).
const MAX_REDIRECTS: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum OpenError {
    #[error("bad address")]
    Address,
    #[error("not https")]
    NotHttps,
    #[error("the address is not allowed")]
    NotAllowed,
    #[error("no answer")]
    NoAnswer,
    #[error("bad redirect")]
    Redirect,
    #[error("HTTP {0}")]
    Status(u16),
    #[error("unexpected size")]
    Size,
}

/// Why [`follow`] got no answer to read.
#[derive(Debug)]
pub(crate) enum FollowError {
    /// The first address is not one the guard accepts.
    Address(NetError),
    /// An address on the way (the first or a redirect's) is refused once resolved.
    Net(NetError),
    Failed(reqwest::Error),
    /// A redirect without a usable target, or too many of them.
    Redirect,
}

/// Sends a GET to `raw` and follows up to five redirects, each address checked by the guard
/// like the first one. The answer may be any status but a redirect.
pub(crate) async fn follow(
    raw: &str,
    policy: Policy,
    timeout: Duration,
    out: Option<&Out>,
) -> Result<reqwest::Response, FollowError> {
    let mut url = validate_url(raw).map_err(FollowError::Address)?;
    for _ in 0..=MAX_REDIRECTS {
        let res = client_by(&url, policy, timeout, out)
            .await
            .map_err(FollowError::Net)?
            .get(url.clone())
            .send()
            .await
            .map_err(|e| match out.and_then(Out::why) {
                Some(why) => FollowError::Net(NetError::WayOut(why)),
                None => FollowError::Failed(e),
            })?;
        if !res.status().is_redirection() {
            return Ok(res);
        }
        url = res
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|l| url.join(l).ok())
            .and_then(|u| validate_url(u.as_str()).ok())
            .ok_or(FollowError::Redirect)?;
    }
    Err(FollowError::Redirect)
}

/// Opens `raw`, whose size is not known beforehand: the caller bounds what it reads. `timeout`
/// covers the whole download; the answer may be any status but a redirect.
pub async fn fetch(raw: &str, policy: Policy, timeout: Duration) -> Result<reqwest::Response, NetError> {
    fetch_by(raw, policy, timeout, None).await
}

/// [`fetch`], by a way out.
pub async fn fetch_by(
    raw: &str,
    policy: Policy,
    timeout: Duration,
    out: Option<&Out>,
) -> Result<reqwest::Response, NetError> {
    follow(raw, policy, timeout, out).await.map_err(|e| match e {
        FollowError::Address(e) | FollowError::Net(e) => e,
        FollowError::Failed(_) => NetError::Unresolvable,
        FollowError::Redirect => NetError::Client,
    })
}

/// Opens `raw` for reading. `timeout` covers the whole download.
pub async fn open(
    raw: &str,
    size: u64,
    policy: Policy,
    timeout: Duration,
) -> Result<reqwest::Response, OpenError> {
    let res = follow(raw, policy, timeout, None).await.map_err(|e| match e {
        FollowError::Address(_) => OpenError::Address,
        FollowError::Net(NetError::HttpsRequired) => OpenError::NotHttps,
        FollowError::Net(NetError::Unresolvable) => OpenError::NoAnswer,
        FollowError::Net(_) => OpenError::NotAllowed,
        FollowError::Failed(_) => OpenError::NoAnswer,
        FollowError::Redirect => OpenError::Redirect,
    })?;
    let status = res.status();
    if !status.is_success() {
        return Err(OpenError::Status(status.as_u16()));
    }
    if res.content_length().is_some_and(|n| n != size) {
        return Err(OpenError::Size);
    }
    Ok(res)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn public_downloads_need_https_and_a_public_address() {
        let open = |u: &'static str| open(u, 1, Policy::PublicOnly, Duration::from_secs(1));
        assert_eq!(open("ftp://x.test/a").await.err(), Some(OpenError::Address));
        assert_eq!(open("http://1.1.1.1/a").await.err(), Some(OpenError::NotHttps));
        assert_eq!(
            open("https://127.0.0.1/a").await.err(),
            Some(OpenError::NotAllowed)
        );
        assert_eq!(
            open("https://169.254.169.254/latest").await.err(),
            Some(OpenError::NotAllowed)
        );
    }
}

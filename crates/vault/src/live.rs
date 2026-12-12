//! Live import (V-004b): reads items from a running password manager instead of an export file.
//!
//! - 1Password Connect (`/v1/vaults`, `/v1/vaults/{id}/items`, `/v1/vaults/{id}/items/{id}`) with a
//!   Connect token the person types for this import only.
//! - Bitwarden's `bw serve` (`/status`, `/list/object/items`, `/list/object/folders`), which needs
//!   no token but must be unlocked.
//!
//! Read-only: only GET requests are sent. Every request goes through the egress guard; private
//! addresses (a Connect server on the LAN, `bw serve` on the same machine) are reached only when
//! an administrator listed their origin in `BRAGNAN_VAULT_IMPORT_PRIVATE`. The token is never
//! stored or logged, and responses are wiped from memory once parsed.

use std::time::Duration;

use bragnan_core::error::Error;
use bragnan_net::{Policy, Url};
use futures_util::{StreamExt, TryStreamExt};
use serde_json::Value;
use zeroize::Zeroizing;

use crate::transfer::{self, MAX_FILE, MAX_ITEMS, Parsed};

/// Largest single item read from 1Password Connect.
pub(crate) const MAX_ITEM: usize = 1024 * 1024;
/// Items read at the same time from 1Password Connect.
const PARALLEL: usize = 8;
pub(crate) const TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    OnePasswordConnect,
    BitwardenServe,
}

impl Source {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "1password_connect" => Some(Self::OnePasswordConnect),
            "bitwarden_serve" => Some(Self::BitwardenServe),
            _ => None,
        }
    }
}

/// Where to read from. `token` is required for 1Password Connect.
pub struct Target<'a> {
    pub source: Source,
    pub url: &'a str,
    pub token: Option<&'a str>,
    /// Origins (`scheme://host:port`) an administrator allowed on private networks.
    pub private_origins: &'a [String],
}

fn fail(code: &'static str) -> Error {
    Error::field("url", code)
}

/// The base URL with a trailing slash, and the egress policy that applies to it.
pub fn endpoint(raw: &str, private_origins: &[String]) -> Result<(Url, Policy), Error> {
    let mut url = bragnan_net::validate_url(raw).map_err(|_| fail("invalid"))?;
    if url.query().is_some() {
        return Err(fail("invalid"));
    }
    if !url.path().ends_with('/') {
        let p = format!("{}/", url.path());
        url.set_path(&p);
    }
    let origin = url.origin().ascii_serialization();
    let policy = if private_origins.contains(&origin) {
        Policy::AllowPrivate
    } else {
        Policy::PublicOnly
    };
    Ok((url, policy))
}

pub(crate) fn net_error(e: bragnan_net::NetError) -> Error {
    match e {
        // A private address the administrator did not allow, or HTTP to a public host.
        bragnan_net::NetError::Forbidden | bragnan_net::NetError::HttpsRequired => fail("not_allowed"),
        bragnan_net::NetError::Unresolvable | bragnan_net::NetError::Client => fail("unreachable"),
        _ => fail("invalid"),
    }
}

pub(crate) async fn get(
    client: &bragnan_net::reqwest::Client,
    url: Url,
    token: Option<&str>,
    max: usize,
) -> Result<Zeroizing<Vec<u8>>, Error> {
    let mut req = client.get(url).header("Accept", "application/json");
    if let Some(t) = token {
        req = req.bearer_auth(t);
    }
    let mut res = req.send().await.map_err(|_| fail("unreachable"))?;
    match res.status().as_u16() {
        200..=299 => {}
        401 | 403 => return Err(fail("unauthorized")),
        _ => return Err(fail("unreachable")),
    }
    if res.content_length().is_some_and(|n| n > max as u64) {
        return Err(fail("too_large"));
    }
    let mut body = Zeroizing::new(Vec::new());
    while let Some(chunk) = res.chunk().await.map_err(|_| fail("unreachable"))? {
        if body.len() + chunk.len() > max {
            return Err(fail("too_large"));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

pub(crate) fn json(bytes: &[u8]) -> Result<Value, Error> {
    serde_json::from_slice(bytes).map_err(|_| fail("unreadable"))
}

/// Ids from the source end up in request paths: only plain identifiers are accepted.
pub(crate) fn safe_id(v: &Value) -> Result<String, Error> {
    let id = v.get("id").and_then(Value::as_str).unwrap_or_default();
    if id.is_empty() || id.len() > 64 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(fail("unreadable"));
    }
    Ok(id.to_owned())
}

/// Reads every supported item, in a stable order (see [`transfer::sort_stable`]).
pub async fn read(t: Target<'_>) -> Result<Parsed, Error> {
    let (base, policy) = endpoint(t.url, t.private_origins)?;
    let client = bragnan_net::client_for(&base, policy, TIMEOUT)
        .await
        .map_err(net_error)?;
    let join = |path: &str| base.join(path).map_err(|_| fail("invalid"));
    let mut parsed = match t.source {
        Source::BitwardenServe => {
            let status = json(&get(&client, join("status")?, None, 64 * 1024).await?)?;
            let state = status
                .pointer("/data/template/status")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if state != "unlocked" {
                return Err(fail("locked"));
            }
            let items = get(&client, join("list/object/items")?, None, MAX_FILE).await?;
            let folders = get(&client, join("list/object/folders")?, None, MAX_FILE).await?;
            transfer::bitwarden_serve(&items, &folders)?
        }
        Source::OnePasswordConnect => {
            let token = t
                .token
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .ok_or_else(|| Error::field("token", "required"))?;
            let vaults = json(&get(&client, join("v1/vaults")?, Some(token), MAX_FILE).await?)?;
            let mut out = Vec::new();
            let mut total = 0usize;
            for vault in vaults.as_array().into_iter().flatten() {
                let id = safe_id(vault)?;
                let name = vault
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let list = json(
                    &get(
                        &client,
                        join(&format!("v1/vaults/{id}/items"))?,
                        Some(token),
                        MAX_FILE,
                    )
                    .await?,
                )?;
                let ids: Vec<String> = list
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(safe_id)
                    .collect::<Result<_, _>>()?;
                total += ids.len();
                if total > MAX_ITEMS {
                    return Err(fail("too_many"));
                }
                let urls: Vec<Url> = ids
                    .iter()
                    .map(|i| join(&format!("v1/vaults/{id}/items/{i}")))
                    .collect::<Result<_, _>>()?;
                let items: Vec<Value> = futures_util::stream::iter(urls)
                    .map(|u| {
                        let client = &client;
                        async move { json(&get(client, u, Some(token), MAX_ITEM).await?) }
                    })
                    .buffer_unordered(PARALLEL)
                    .try_collect()
                    .await?;
                out.push((name, items));
            }
            let parsed = transfer::one_password_connect(&out);
            wipe(&mut out);
            parsed?
        }
    };
    transfer::sort_stable(&mut parsed);
    Ok(parsed)
}

/// Clears the item values read from 1Password before the memory is freed.
fn wipe(vaults: &mut [(String, Vec<Value>)]) {
    use zeroize::Zeroize;
    fn clear(v: &mut Value) {
        match v {
            Value::String(s) => s.zeroize(),
            Value::Array(a) => a.iter_mut().for_each(clear),
            Value::Object(m) => m.values_mut().for_each(clear),
            _ => {}
        }
    }
    for (_, items) in vaults {
        items.iter_mut().for_each(clear);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_addresses_need_an_allowed_origin() {
        let allowed = vec!["http://127.0.0.1:8087".to_string()];
        let (u, p) = endpoint("http://127.0.0.1:8087", &allowed).unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(u.as_str(), "http://127.0.0.1:8087/");
        assert_eq!(p, Policy::AllowPrivate);
        let (_, p) = endpoint("http://127.0.0.1:9999/", &allowed).unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(p, Policy::PublicOnly);
        assert!(endpoint("http://u:p@127.0.0.1:8087/", &allowed).is_err());
        assert!(endpoint("http://127.0.0.1:8087/?x=1", &allowed).is_err());
        assert!(endpoint("file:///etc/passwd", &allowed).is_err());
    }

    #[test]
    fn ids_used_in_paths_are_plain() {
        assert!(safe_id(&serde_json::json!({"id": "abc-123"})).is_ok());
        for bad in ["../x", "a/b", "", "a?b"] {
            assert!(safe_id(&serde_json::json!({ "id": bad })).is_err(), "{bad}");
        }
    }
}

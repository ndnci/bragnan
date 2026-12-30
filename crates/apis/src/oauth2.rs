//! OAuth 2 client credentials (RFC 6749 §4.4): the client id and secret of a login in the vault are
//! exchanged for a short-lived token. The token is kept in memory only, never in the database.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use bragnan_net::reqwest::header::{ACCEPT, CONTENT_TYPE, HeaderMap, HeaderValue};
use bragnan_net::reqwest::{Method, Url};
use serde::Deserialize;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::http::{Call, Failure, Key, Net, send};
use crate::{Auth, endpoint};

/// A token is renewed when it has less than this left.
const MARGIN: Duration = Duration::from_secs(30);
/// Tokens kept at once; the oldest to expire leaves first.
const MAX_KEPT: usize = 1_000;

struct Kept {
    token: Zeroizing<String>,
    until: Instant,
}

/// Tokens by item of the vault and by how they were asked for.
static TOKENS: LazyLock<Mutex<HashMap<(Uuid, String), Kept>>> = LazyLock::new(Default::default);

#[derive(Deserialize)]
struct Granted {
    access_token: String,
    expires_in: Option<u64>,
}

fn kept(id: &(Uuid, String)) -> Option<Zeroizing<String>> {
    let tokens = TOKENS.lock().unwrap_or_else(PoisonError::into_inner);
    tokens
        .get(id)
        .filter(|k| k.until > Instant::now() + MARGIN)
        .map(|k| k.token.clone())
}

fn keep(id: (Uuid, String), token: Zeroizing<String>, seconds: u64) {
    let mut tokens = TOKENS.lock().unwrap_or_else(PoisonError::into_inner);
    let now = Instant::now();
    tokens.retain(|_, k| k.until > now);
    if tokens.len() >= MAX_KEPT
        && let Some(oldest) = tokens
            .iter()
            .min_by_key(|(_, k)| k.until)
            .map(|(id, _)| id.clone())
    {
        tokens.remove(&oldest);
    }
    let until = now + Duration::from_secs(seconds.min(24 * 3600));
    tokens.insert(id, Kept { token, until });
}

/// Forgets the tokens of an item: its values changed, or the API refused them.
pub fn forget(secret_id: Uuid) {
    let mut tokens = TOKENS.lock().unwrap_or_else(PoisonError::into_inner);
    tokens.retain(|(id, _), _| *id != secret_id);
}

/// For [`Auth::Oauth2`], exchanges `key` for a token: what to sign the call with. Any other way of
/// signing in is returned as it is. `secret_id`: the item, when it is saved (its token is kept).
pub async fn exchange(
    auth: &Auth,
    key: Key,
    secret_id: Option<Uuid>,
    net: Net<'_>,
) -> Result<(Auth, Key), Failure> {
    if auth.sign_in_page().is_some() {
        // Renewed when it was opened (`crate::account`); an app's own secret is not a token.
        return if key.is_signed_in() {
            Ok((Auth::Bearer, key))
        } else {
            Err(Failure::Key("sign_in"))
        };
    }
    let Auth::Oauth2 { token_url, scopes } = auth else {
        return Ok((auth.clone(), key));
    };
    let scope = scopes.join(" ");
    let id = secret_id.map(|s| (s, format!("{token_url} {scope}")));
    if let Some(token) = id.as_ref().and_then(kept) {
        return Ok((Auth::Bearer, signed(key, &token)));
    }
    if key.username().is_none_or(str::is_empty) {
        return Err(Failure::Key("login_needed"));
    }
    let (url, policy) = endpoint(token_url, net.private).map_err(|_| Failure::NotAllowed)?;
    let mut form = vec![("grant_type", "client_credentials")];
    if !scope.is_empty() {
        form.push(("scope", &scope));
    }
    let body = Url::parse_with_params("https://x/", &form)
        .ok()
        .and_then(|u| u.query().map(str::to_owned))
        .unwrap_or_default();
    let mut headers = HeaderMap::new();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/x-www-form-urlencoded"),
    );
    headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
    let call = Call {
        method: Method::POST,
        url,
        policy,
        headers,
        body: body.into_bytes(),
        max: 64 * 1024,
        timeout: Duration::from_secs(20),
    };
    let mut signer = Key::new(key.username(), key.secret());
    let answer = send(call, &Auth::Basic { username: None }, Some(&mut signer), net.out).await?;
    if !answer.ok() {
        return Err(if answer.status >= 500 {
            Failure::Unreachable
        } else {
            Failure::SignIn
        });
    }
    let granted: Granted = serde_json::from_str(&answer.body).map_err(|_| Failure::SignIn)?;
    let token = Zeroizing::new(granted.access_token);
    if let Some(id) = id {
        keep(id, token.clone(), granted.expires_in.unwrap_or(300));
    }
    Ok((Auth::Bearer, signed(key, &token)))
}

/// The token, with the values it came from still hidden from every answer.
fn signed(key: Key, token: &str) -> Key {
    let mut signed = Key::new(None, token);
    signed.follow(key);
    signed
}

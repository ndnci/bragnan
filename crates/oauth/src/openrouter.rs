//! OpenRouter in one click (ADR-0070), through OpenRouter's own sign-in:
//! openrouter.ai/docs/guides/overview/auth/oauth ("OAuth PKCE").
//!
//! The person signs in at OpenRouter and allows Bragnan; OpenRouter makes an API key on their
//! account and sends a code back, which Bragnan exchanges for that key with the PKCE verifier only
//! it holds. The key is then sealed like any provider key. Two ways back, both in OpenRouter's
//! documentation:
//!
//! - **redirect**: the browser comes back to `<public URL>/api/v1/providers/openrouter/callback`
//!   with the code and the `state` Bragnan sent. Used when the public URL is HTTPS or on this
//!   computer (OpenRouter accepts localhost on any port).
//! - **paste** ("headless"): without a callback URL, OpenRouter shows the code and the person
//!   pastes it into Bragnan. Used for an instance at a plain-HTTP address on a local network.
//!
//! Either way the attempt is single use, lasts ten minutes and only its owner can finish it
//! ([`crate::flow`]); the code alone is useless without the verifier.

use bragnan_core::error::Error;
use bragnan_db::{Db, Scope};
use bragnan_net::Url;
use bragnan_vault::Envelope;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use crate::flow::{self, pkce};
use crate::{Clients, Failure, Provider, Purpose};

/// Where OpenRouter sends the browser back, under the public URL.
pub const CALLBACK_PATH: &str = "/api/v1/providers/openrouter/callback";
/// The name of the key OpenRouter makes, prefilled on its page.
pub const KEY_LABEL: &str = "Bragnan";
/// Where people see and revoke their keys.
pub const KEYS_URL: &str = "https://openrouter.ai/settings/keys";

/// How the code comes back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
#[schema(as = OpenRouterReturn)]
pub enum Return {
    /// OpenRouter sends the browser back to Bragnan.
    Redirect,
    /// OpenRouter shows the code; the person pastes it into Bragnan.
    Paste,
}

/// How this instance gets the code back: a redirect when its public URL is HTTPS or on this
/// computer, else the code to paste.
pub fn return_for(public_url: &str) -> Return {
    let Ok(url) = Url::parse(public_url) else {
        return Return::Paste;
    };
    let local = matches!(
        url.host(),
        Some(url::Host::Domain("localhost"))
            | Some(url::Host::Ipv4(std::net::Ipv4Addr::LOCALHOST))
            | Some(url::Host::Ipv6(std::net::Ipv6Addr::LOCALHOST))
    );
    if url.scheme() == "https" || local {
        Return::Redirect
    } else {
        Return::Paste
    }
}

#[derive(Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
struct AttemptSecrets {
    code_verifier: String,
}

/// A started connection.
pub struct Started {
    /// Where to send the person.
    pub url: String,
    pub back: Return,
    /// Given back to the browser for [`Return::Paste`] only, to send with the pasted code.
    pub state: Option<Zeroizing<String>>,
}

/// Starts a connection; `extra` (the provider's label, sharing) is given back by [`complete`].
pub async fn begin(
    db: &Db,
    env: &Envelope,
    clients: &Clients,
    scope: Scope,
    extra: Value,
) -> Result<Started, Error> {
    let subs = &clients.subscriptions;
    let base = subs.openrouter_url.trim_end_matches('/');
    let (mut url, _) = clients.checked(&format!("{base}/auth")).map_err(Error::from)?;
    let back = return_for(&subs.public_url);
    let (verifier, challenge) = pkce();
    let secrets = AttemptSecrets {
        code_verifier: verifier.to_string(),
    };
    let plain = Zeroizing::new(serde_json::to_vec(&secrets).map_err(Error::internal)?);
    let state = Zeroizing::new(
        flow::record(
            db,
            env,
            scope,
            Provider::Openrouter,
            Purpose::Model,
            &json!({ "extra": extra, "back": back }),
            &plain,
        )
        .await?,
    );
    {
        let mut q = url.query_pairs_mut();
        if back == Return::Redirect {
            q.append_pair(
                "callback_url",
                &format!("{}{CALLBACK_PATH}", subs.public_url.trim_end_matches('/')),
            );
            q.append_pair("state", &state);
        }
        q.append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("key_label", KEY_LABEL);
    }
    Ok(Started {
        url: url.into(),
        back,
        state: (back == Return::Paste).then_some(state),
    })
}

/// A key OpenRouter made for the person, with what [`begin`] was given.
pub struct Completed {
    pub key: Zeroizing<String>,
    pub extra: Value,
    pub attempt_id: Uuid,
}

/// Exchanges the code for the key, in the scope of the person who comes back.
pub async fn complete(
    db: &Db,
    env: &Envelope,
    clients: &Clients,
    scope: Scope,
    state: &str,
    code: Option<&str>,
) -> Result<Completed, Failure> {
    let attempt = flow::consume(db, env, scope, Provider::Openrouter, state).await?;
    let secrets: AttemptSecrets = serde_json::from_slice(&attempt.secrets).map_err(|_| Failure::Expired)?;
    let code = code
        .map(str::trim)
        .filter(|c| !c.is_empty() && c.len() <= 4096)
        .ok_or(Failure::Denied)?;
    let base = clients.subscriptions.openrouter_url.trim_end_matches('/');
    let reply = crate::http::post_json(
        clients,
        &format!("{base}/api/v1/auth/keys"),
        &json!({
            "code": code,
            "code_verifier": secrets.code_verifier,
            "code_challenge_method": "S256",
        }),
        "application/json",
    )
    .await?;
    match reply.status {
        200 => {}
        400 | 403 => return Err(Failure::Refused("invalid_code".into())),
        _ => return Err(Failure::Unreachable),
    }
    let key = reply
        .body
        .get("key")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|k| !k.is_empty() && k.len() <= 500)
        .ok_or(Failure::InvalidResponse)?;
    Ok(Completed {
        key: Zeroizing::new(key.to_owned()),
        extra: attempt.context.get("extra").cloned().unwrap_or(Value::Null),
        attempt_id: attempt.id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_code_comes_back_by_redirect_when_it_can() {
        assert_eq!(return_for("https://bragnan.example.org"), Return::Redirect);
        assert_eq!(return_for("http://localhost:3000"), Return::Redirect);
        assert_eq!(return_for("http://127.0.0.1:8080"), Return::Redirect);
        assert_eq!(return_for("http://192.168.1.20:3000"), Return::Paste);
        assert_eq!(return_for("http://bragnan.lan"), Return::Paste);
    }
}

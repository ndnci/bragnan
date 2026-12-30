//! APIs that act for somebody once they signed in on a page of the service's own (ADR-0272).
//!
//! The person registers an app at the service and gives Bragnan its ID and its secret, a login of the vault.
//! They are sent to the service's page with them ([`begin`]), and the token of their sign-in is kept and renewed
//! by `bragnan_oauth`: a call opens it for itself ([`keys`]), as it opens a key of the vault.

use bragnan_core::error::Error;
use bragnan_db::{Db, Scope, db_err};
use bragnan_oauth::flow::{self, ApiSignIn, Own, Start};
use bragnan_oauth::{Clients, Provider, Purpose};
use bragnan_vault::Envelope;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::http::Key;
use crate::store::{self, Connection};
use crate::{Auth, Target};

/// Starts a sign-in for the API of `c`; returns the address to send the browser to. `clients` reaches the
/// private origins an administrator allowed for APIs ([`Clients::also_reaching`]).
pub async fn begin(
    db: &Db,
    env: &Envelope,
    clients: &Clients,
    scope: Scope,
    c: &Connection,
    target: &Target,
) -> Result<String, Error> {
    let Auth::Account {
        authorize_url,
        token_url,
        scopes,
    } = &target.auth
    else {
        return Err(Error::field("auth", "invalid"));
    };
    let secret_id = c.secret_id.ok_or_else(|| Error::field("secret_id", "required"))?;
    let mut tx = db.scoped(scope).await?;
    let app = store::key(&mut tx, env, scope, secret_id, true, "api:sign-in").await;
    // The use is in the history of the vault, whatever came of it.
    tx.commit().await.map_err(db_err)?;
    let app = app?;
    let client_id = app.username().unwrap_or_default().trim().to_owned();
    if client_id.is_empty() {
        return Err(Error::field("secret_id", "login_needed"));
    }
    let start = Start {
        provider: Provider::Api,
        purpose: Purpose::Api,
        target_id: Some(c.id),
        connection_id: c.oauth_connection_id,
        extra: signed_for(c, target),
        login_hint: None,
    };
    let own = Own::Api(ApiSignIn {
        authorize_url: authorize_url.clone(),
        token_url: token_url.clone(),
        scopes: scopes.clone(),
        client_id,
        client_secret: Zeroizing::new(app.secret().to_owned()),
        name: c.name.clone(),
    });
    flow::begin(db, env, clients, scope, start, Some(own)).await
}

/// What a sign-in is for, kept with it while the person is at the service. Nothing secret.
fn signed_for(c: &Connection, target: &Target) -> serde_json::Value {
    serde_json::json!({ "auth": target.auth, "app": c.secret_id })
}

/// Whether a sign-in that comes back is still the one `c` asks for: the same app, and the same rights.
pub fn is_for(done: &flow::Completed, c: &Connection, target: &Target) -> bool {
    done.purpose == Purpose::Api && done.extra == signed_for(c, target)
}

/// What a call takes: a connection's key, and the account it is signed in with.
#[derive(Debug, Clone, Copy, Default)]
pub struct Held {
    pub secret_id: Option<Uuid>,
    pub account: Option<Uuid>,
}

impl From<&Connection> for Held {
    fn from(c: &Connection) -> Self {
        Self {
            secret_id: c.secret_id,
            account: c.oauth_connection_id,
        }
    }
}

/// Opens everything a call to `target` takes, for one use: the key in the vault ([`store::keys`]), or the token
/// of the account the person signed in to, renewed when it is about to end.
#[allow(clippy::too_many_arguments)]
pub async fn keys(
    db: &Db,
    env: &Envelope,
    clients: &Clients,
    scope: Scope,
    target: &Target,
    held: Held,
    reason: &str,
) -> Result<Option<Key>, Error> {
    if target.auth.sign_in_page().is_none() {
        let mut tx = db.scoped(scope).await?;
        let key = store::keys(&mut tx, env, scope, target, held.secret_id, reason).await;
        tx.commit().await.map_err(db_err)?;
        return key;
    }
    let account = held.account.ok_or_else(|| Error::field("secret_id", "sign_in"))?;
    let token = bragnan_oauth::connections::access_token(db, env, clients, scope, account).await?;
    let mut key = Some(Key::of_account(&token));
    if !target.secret_headers.is_empty() {
        let mut tx = db.scoped(scope).await?;
        let added = store::add_headers(&mut tx, env, scope, target, &mut key, reason).await;
        tx.commit().await.map_err(db_err)?;
        added?;
    }
    Ok(key)
}

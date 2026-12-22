//! Sign-in with an OpenID Connect provider (B-009, ADR-0017).
//!
//! Authorization code flow with PKCE (S256), `state` and `nonce`. Each attempt is single use,
//! expires after 10 minutes and is tied to the browser that started it by a cookie whose hash is
//! stored with the attempt, so a link cannot be completed in someone else's browser. ID tokens are
//! verified against the provider's published keys (RS256, ES256 or EdDSA), issuer, audience,
//! expiry and nonce. A person is recognised by the provider's (issuer, subject) pair; the email is
//! only used once, to link a first sign-in, when the operator allows it and the provider says the
//! address is verified. Two-step sign-in still applies after the provider.
//!
//! The provider creates an account in two cases only, both chosen by the operator: the subject
//! named as the owner becomes the first administrator of an instance nobody has set up, and, when
//! accounts may be created, a person the instance does not know gets a regular one.

use std::time::{Duration as StdDuration, Instant};

use aws_lc_rs::digest;
use aws_lc_rs::signature::{
    ECDSA_P256_SHA256_FIXED, ED25519, RSA_PKCS1_2048_8192_SHA256, RsaPublicKeyComponents, UnparsedPublicKey,
};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use bragnan_core::config::OidcConfig;
use bragnan_core::redact::Secret;
use bragnan_core::{Error, ErrorKind, token};
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::name::PersonName;
use crate::session::{self, IssuedSession, SessionKind, SessionMeta, SessionTtls};
use crate::{bootstrap, validate};

const STATE_PREFIX: &str = "bgo_";
const ATTEMPT_TTL: time::Duration = time::Duration::minutes(10);
const METADATA_TTL: StdDuration = StdDuration::from_secs(3600);
/// Unknown signing keys trigger a refresh at most this often (key rotation at the provider).
const KEYS_REFRESH_MIN: StdDuration = StdDuration::from_secs(60);
const LEEWAY: i64 = 60;
const HTTP_TIMEOUT: StdDuration = StdDuration::from_secs(10);
const MAX_RESPONSE: usize = 256 * 1024;

#[derive(Debug, Clone, Deserialize)]
struct Metadata {
    issuer: String,
    authorization_endpoint: String,
    token_endpoint: String,
    jwks_uri: String,
}

#[derive(Debug, Clone, Deserialize)]
struct Jwk {
    kty: String,
    kid: Option<String>,
    #[serde(rename = "use")]
    use_: Option<String>,
    crv: Option<String>,
    n: Option<String>,
    e: Option<String>,
    x: Option<String>,
    y: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct Jwks {
    keys: Vec<Jwk>,
}

struct Cached {
    meta: Metadata,
    meta_at: Instant,
    keys: Vec<Jwk>,
    keys_at: Instant,
}

/// The configured provider, with its discovery document and keys cached.
pub struct Provider {
    cfg: OidcConfig,
    redirect_uri: String,
    /// Plain http:// is accepted for a loopback issuer outside production (tests, local IdPs).
    allow_http: bool,
    cache: tokio::sync::Mutex<Option<Cached>>,
}

/// How the attempt ends.
#[derive(Debug)]
pub enum Completed {
    SignedIn {
        session: IssuedSession,
        kind: SessionKind,
        /// This sign-in created the first administrator: the instance has just been set up.
        first_admin: bool,
    },
    /// The account has two-step sign-in: continue with this challenge (see [`crate::mfa`]).
    SecondFactor {
        challenge: Secret<String>,
        kind: SessionKind,
    },
    /// A signed-in person linked their account.
    Linked,
    /// No account is linked to this identity (and none could be linked by email).
    NoAccount,
}

pub struct Started {
    /// Where to send the browser.
    pub url: String,
    /// Value of the binding cookie to set on the browser.
    pub binding: Secret<String>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct LinkedIdentity {
    pub id: Uuid,
    pub email: Option<String>,
    pub created_at: OffsetDateTime,
    pub last_used_at: Option<OffsetDateTime>,
}

#[derive(Debug, Deserialize)]
struct Claims {
    iss: String,
    sub: String,
    aud: Audience,
    azp: Option<String>,
    exp: i64,
    iat: Option<i64>,
    nonce: Option<String>,
    email: Option<String>,
    #[serde(default, deserialize_with = "bool_or_string")]
    email_verified: Option<bool>,
    name: Option<String>,
    given_name: Option<String>,
    family_name: Option<String>,
    locale: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Audience {
    One(String),
    Many(Vec<String>),
}

impl Audience {
    fn contains(&self, id: &str) -> bool {
        match self {
            Audience::One(a) => a == id,
            Audience::Many(v) => v.iter().any(|a| a == id),
        }
    }
    fn len(&self) -> usize {
        match self {
            Audience::One(_) => 1,
            Audience::Many(v) => v.len(),
        }
    }
}

/// Some providers send `"email_verified": "true"`.
fn bool_or_string<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<bool>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum V {
        B(bool),
        S(String),
    }
    Ok(match Option::<V>::deserialize(d)? {
        Some(V::B(b)) => Some(b),
        Some(V::S(s)) => Some(s.eq_ignore_ascii_case("true")),
        None => None,
    })
}

fn refused() -> Error {
    Error::new(
        ErrorKind::Unauthenticated,
        "This sign-in could not be completed. Try again.",
    )
}

fn provider_error(what: &str) -> Error {
    tracing::warn!(target: "bragnan::oidc", "{what}");
    refused()
}

impl Provider {
    pub fn new(cfg: OidcConfig, public_url: &str, production: bool) -> Self {
        let allow_http = !production && cfg.issuer.starts_with("http://");
        Self {
            redirect_uri: format!("{}/api/v1/auth/oidc/callback", public_url.trim_end_matches('/')),
            cfg,
            allow_http,
            cache: tokio::sync::Mutex::new(None),
        }
    }

    pub fn name(&self) -> &str {
        &self.cfg.name
    }

    pub fn redirect_uri(&self) -> &str {
        &self.redirect_uri
    }

    /// Whether a subject is named whose first sign-in sets up an instance nobody has set up.
    pub fn names_an_owner(&self) -> bool {
        self.cfg.owner_subject.is_some()
    }

    fn checked_url(&self, raw: &str) -> Result<url::Url, Error> {
        let url = bragnan_net::validate_url(raw).map_err(|_| provider_error("invalid provider URL"))?;
        if url.scheme() != "https" && !self.allow_http {
            return Err(provider_error("provider URL is not https"));
        }
        Ok(url)
    }

    async fn get_json<T: serde::de::DeserializeOwned>(&self, raw: &str) -> Result<T, Error> {
        let url = self.checked_url(raw)?;
        let client = bragnan_net::client_for(&url, bragnan_net::Policy::AllowPrivate, HTTP_TIMEOUT)
            .await
            .map_err(|_| provider_error("provider unreachable"))?;
        let res = client
            .get(url)
            .header("accept", "application/json")
            .send()
            .await
            .map_err(|_| provider_error("provider request failed"))?;
        if !res.status().is_success() {
            return Err(provider_error("provider answered with an error"));
        }
        let bytes = res
            .bytes()
            .await
            .map_err(|_| provider_error("provider response unreadable"))?;
        if bytes.len() > MAX_RESPONSE {
            return Err(provider_error("provider response too large"));
        }
        serde_json::from_slice(&bytes).map_err(|_| provider_error("provider response is not valid JSON"))
    }

    /// Discovery document and keys, fetched on first use and kept for an hour.
    async fn metadata(&self) -> Result<Metadata, Error> {
        let mut cache = self.cache.lock().await;
        if let Some(c) = cache.as_ref().filter(|c| c.meta_at.elapsed() < METADATA_TTL) {
            return Ok(c.meta.clone());
        }
        let issuer = self.cfg.issuer.trim_end_matches('/');
        let meta: Metadata = self
            .get_json(&format!("{issuer}/.well-known/openid-configuration"))
            .await?;
        // The provider must announce exactly the configured issuer (OpenID Connect Discovery §4.3).
        if meta.issuer.trim_end_matches('/') != issuer {
            return Err(provider_error("issuer in the discovery document does not match"));
        }
        let jwks: Jwks = self.get_json(&meta.jwks_uri).await?;
        let now = Instant::now();
        *cache = Some(Cached {
            meta: meta.clone(),
            meta_at: now,
            keys: jwks.keys,
            keys_at: now,
        });
        Ok(meta)
    }

    async fn keys(&self, refresh: bool) -> Result<Vec<Jwk>, Error> {
        let meta = self.metadata().await?;
        let mut cache = self.cache.lock().await;
        let c = cache.as_mut().ok_or_else(refused)?;
        if refresh && c.keys_at.elapsed() >= KEYS_REFRESH_MIN {
            let jwks: Jwks = self.get_json(&meta.jwks_uri).await?;
            c.keys = jwks.keys;
            c.keys_at = Instant::now();
        }
        Ok(c.keys.clone())
    }

    /// Sends a code to the token endpoint: whether it accepted it, and what it answered.
    async fn token_request(
        &self,
        meta: &Metadata,
        code: &str,
        verifier: &str,
    ) -> Result<(bool, Vec<u8>), Error> {
        let url = self.checked_url(&meta.token_endpoint)?;
        let client = bragnan_net::client_for(&url, bragnan_net::Policy::AllowPrivate, HTTP_TIMEOUT)
            .await
            .map_err(|_| provider_error("token endpoint unreachable"))?;
        let mut form = vec![
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", self.redirect_uri.as_str()),
            ("code_verifier", verifier),
        ];
        let mut req = client.post(url).header("accept", "application/json");
        match &self.cfg.client_secret {
            // client_secret_basic, the default authentication method (RFC 6749 §2.3.1).
            Some(secret) => {
                req = req.basic_auth(
                    form_encode(&self.cfg.client_id),
                    Some(form_encode(secret.expose())),
                );
            }
            None => form.push(("client_id", self.cfg.client_id.as_str())),
        }
        let body = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(&form)
            .finish();
        let res = req
            .header("content-type", "application/x-www-form-urlencoded")
            .body(body)
            .send()
            .await
            .map_err(|_| provider_error("token request failed"))?;
        let accepted = res.status().is_success();
        let bytes = res
            .bytes()
            .await
            .map_err(|_| provider_error("token response unreadable"))?;
        if bytes.len() > MAX_RESPONSE {
            return Err(provider_error("token response too large"));
        }
        Ok((accepted, bytes.to_vec()))
    }

    /// Before an administrator's settings are saved: the provider answers at this address, and
    /// knows this client. A made-up code is sent, which it refuses in any case, with
    /// `invalid_client` when the client ID or its secret is wrong (RFC 6749 §5.2).
    pub async fn check(&self) -> Result<(), Error> {
        let meta = self
            .metadata()
            .await
            .map_err(|_| Error::field("issuer", "unreachable"))?;
        let (_, bytes) = self
            .token_request(&meta, "bragnan-settings-check", "bragnan-settings-check")
            .await
            .map_err(|_| Error::field("issuer", "unreachable"))?;
        #[derive(Deserialize)]
        struct Refusal {
            error: Option<String>,
        }
        let code = serde_json::from_slice::<Refusal>(&bytes)
            .ok()
            .and_then(|r| r.error);
        match code.as_deref() {
            Some("invalid_client" | "unauthorized_client") => Err(Error::field("client_id", "refused")),
            _ => Ok(()),
        }
    }

    async fn exchange(&self, meta: &Metadata, code: &str, verifier: &str) -> Result<String, Error> {
        #[derive(Deserialize)]
        struct TokenResponse {
            id_token: Option<String>,
        }
        let (accepted, bytes) = self.token_request(meta, code, verifier).await?;
        if !accepted {
            return Err(provider_error("the provider refused the authorization code"));
        }
        let body: TokenResponse =
            serde_json::from_slice(&bytes).map_err(|_| provider_error("token response is not valid JSON"))?;
        body.id_token
            .ok_or_else(|| provider_error("the provider sent no ID token"))
    }

    async fn verify(&self, meta: &Metadata, jwt: &str, nonce: &str) -> Result<Claims, Error> {
        let keys = self.keys(false).await?;
        let claims = match verify_id_token(jwt, &keys, meta, &self.cfg.client_id, nonce, now()) {
            Err(VerifyError::UnknownKey) => {
                let keys = self.keys(true).await?;
                verify_id_token(jwt, &keys, meta, &self.cfg.client_id, nonce, now())
            }
            other => other,
        };
        claims.map_err(|e| provider_error(&format!("ID token rejected: {e:?}")))
    }
}

fn now() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp()
}

/// `application/x-www-form-urlencoded` for Basic credentials (RFC 6749 §2.3.1).
fn form_encode(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

#[derive(Debug, PartialEq, Eq)]
enum VerifyError {
    Malformed,
    Algorithm,
    UnknownKey,
    Signature,
    Issuer,
    Audience,
    Expired,
    Nonce,
}

/// Verifies a compact JWS ID token (see [`testing::verify`]).
fn verify_id_token(
    jwt: &str,
    keys: &[Jwk],
    meta: &Metadata,
    client_id: &str,
    nonce: &str,
    now: i64,
) -> Result<Claims, VerifyError> {
    #[derive(Deserialize)]
    struct Header {
        alg: String,
        kid: Option<String>,
    }
    let mut parts = jwt.split('.');
    let (Some(h), Some(p), Some(s), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
        return Err(VerifyError::Malformed);
    };
    let b64 = |v: &str| URL_SAFE_NO_PAD.decode(v).map_err(|_| VerifyError::Malformed);
    let header: Header = serde_json::from_slice(&b64(h)?).map_err(|_| VerifyError::Malformed)?;
    let sig = b64(s)?;
    let signed = &jwt.as_bytes()[..h.len() + 1 + p.len()];
    let kty = match header.alg.as_str() {
        "RS256" => "RSA",
        "ES256" => "EC",
        "EdDSA" => "OKP",
        // `none`, HMAC (a public client secret would be the key) and anything else are refused.
        _ => return Err(VerifyError::Algorithm),
    };
    let candidates: Vec<&Jwk> = keys
        .iter()
        .filter(|k| k.kty == kty && k.use_.as_deref().is_none_or(|u| u == "sig"))
        .filter(|k| match (&header.kid, &k.kid) {
            (Some(want), Some(have)) => want == have,
            (Some(_), None) => false,
            (None, _) => true,
        })
        .collect();
    // Without a key id, only an unambiguous key set is accepted.
    let key = match candidates.as_slice() {
        [k] => *k,
        _ => return Err(VerifyError::UnknownKey),
    };
    let ok = match header.alg.as_str() {
        "RS256" => {
            let (Some(n), Some(e)) = (&key.n, &key.e) else {
                return Err(VerifyError::UnknownKey);
            };
            RsaPublicKeyComponents {
                n: b64(n)?,
                e: b64(e)?,
            }
            .verify(&RSA_PKCS1_2048_8192_SHA256, signed, &sig)
            .is_ok()
        }
        "ES256" => {
            let (Some("P-256"), Some(x), Some(y)) = (key.crv.as_deref(), &key.x, &key.y) else {
                return Err(VerifyError::UnknownKey);
            };
            let mut point = vec![0x04];
            point.extend(b64(x)?);
            point.extend(b64(y)?);
            UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, point)
                .verify(signed, &sig)
                .is_ok()
        }
        _ => {
            let (Some("Ed25519"), Some(x)) = (key.crv.as_deref(), &key.x) else {
                return Err(VerifyError::UnknownKey);
            };
            UnparsedPublicKey::new(&ED25519, b64(x)?)
                .verify(signed, &sig)
                .is_ok()
        }
    };
    if !ok {
        return Err(VerifyError::Signature);
    }
    let claims: Claims = serde_json::from_slice(&b64(p)?).map_err(|_| VerifyError::Malformed)?;
    if claims.iss.trim_end_matches('/') != meta.issuer.trim_end_matches('/') {
        return Err(VerifyError::Issuer);
    }
    if !claims.aud.contains(client_id) {
        return Err(VerifyError::Audience);
    }
    // With several audiences, the token must have been issued to us (OIDC Core §3.1.3.7).
    if claims.aud.len() > 1 && claims.azp.as_deref() != Some(client_id) {
        return Err(VerifyError::Audience);
    }
    if claims.exp + LEEWAY < now || claims.iat.is_some_and(|iat| iat > now + LEEWAY) {
        return Err(VerifyError::Expired);
    }
    let nonce_ok = claims
        .nonce
        .as_deref()
        .is_some_and(|n| token::ct_eq(n.as_bytes(), nonce.as_bytes()));
    if !nonce_ok {
        return Err(VerifyError::Nonce);
    }
    if claims.sub.is_empty() || claims.sub.len() > 255 {
        return Err(VerifyError::Malformed);
    }
    Ok(claims)
}

/// Who an ID token says signed in, once its signature and claims are verified.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedIdToken {
    pub subject: String,
    pub email: Option<String>,
    /// `email_verified` was the boolean `true` (or `"true"`).
    pub email_verified: bool,
}

/// Verifies an ID token another sign-in received (a ChatGPT sign-in, ADR-0070) against the
/// issuer's key set `jwks`: RS256, ES256 or EdDSA signature, issuer, audience `client_id`,
/// expiry and `nonce`, as for the instance's own sign-in provider. The error names the check that
/// failed (`UnknownKey` when no key of the set matches: fetch the set again once).
pub fn verify_id_token_with(
    jwt: &str,
    jwks: &serde_json::Value,
    issuer: &str,
    client_id: &str,
    nonce: &str,
) -> Result<VerifiedIdToken, String> {
    let keys: Jwks = serde_json::from_value(jwks.clone()).map_err(|_| "Malformed".to_owned())?;
    let meta = Metadata {
        issuer: issuer.into(),
        authorization_endpoint: String::new(),
        token_endpoint: String::new(),
        jwks_uri: String::new(),
    };
    let c = verify_id_token(jwt, &keys.keys, &meta, client_id, nonce, now()).map_err(|e| format!("{e:?}"))?;
    Ok(VerifiedIdToken {
        subject: c.sub,
        email: c
            .email
            .map(|e| e.trim().to_owned())
            .filter(|e| e.contains('@') && e.len() <= 254),
        email_verified: c.email_verified == Some(true),
    })
}

/// Starts a sign-in (`link_to` empty) or links the signed-in person's account (`link_to` set).
pub async fn begin(
    db: &Db,
    provider: &Provider,
    kind: SessionKind,
    link_to: Option<Scope>,
) -> Result<Started, Error> {
    let meta = provider.metadata().await?;
    let mut url = provider.checked_url(&meta.authorization_endpoint)?;
    let state = token::issue(STATE_PREFIX);
    let binding = token::issue("");
    let nonce = URL_SAFE_NO_PAD.encode(token::random_bytes::<32>());
    let verifier = URL_SAFE_NO_PAD.encode(token::random_bytes::<32>());
    let challenge = URL_SAFE_NO_PAD.encode(digest::digest(&digest::SHA256, verifier.as_bytes()));

    let mut tx = db.system().begin().await.map_err(db_err)?;
    sqlx::query("DELETE FROM oidc_states WHERE expires_at < now() - interval '1 day'")
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    sqlx::query(
        "INSERT INTO oidc_states (id, state_hash, binding_hash, nonce, code_verifier, tenant_id, user_id,
                                  session_kind, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(bragnan_core::ids::new_id())
    .bind(&state.hash)
    .bind(&binding.hash)
    .bind(&nonce)
    .bind(&verifier)
    .bind(link_to.map(|s| s.tenant_id))
    .bind(link_to.map(|s| s.user_id))
    .bind(kind.as_str())
    .bind(OffsetDateTime::now_utc() + ATTEMPT_TTL)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;

    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", &provider.cfg.client_id)
        .append_pair("redirect_uri", &provider.redirect_uri)
        .append_pair("scope", &provider.cfg.scopes)
        .append_pair("state", state.plaintext.expose())
        .append_pair("nonce", &nonce)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256");
    if link_to.is_some() {
        // Linking proves a fresh sign-in at the provider, not a remembered one.
        url.query_pairs_mut().append_pair("prompt", "login");
    }
    Ok(Started {
        url: url.into(),
        binding: binding.plaintext,
    })
}

type StateRow = (Uuid, Vec<u8>, String, String, Option<Uuid>, Option<Uuid>, String);

/// Finishes an attempt with the provider's answer (system path).
pub async fn complete(
    db: &Db,
    provider: &Provider,
    state: &str,
    binding: Option<&str>,
    code: &str,
    ttls: SessionTtls,
    meta_req: &SessionMeta,
) -> Result<Completed, Error> {
    // Single use: the attempt is consumed before anything else, even if it then fails.
    let mut tx = db.system().begin().await.map_err(db_err)?;
    let row: Option<StateRow> = sqlx::query_as(
        "UPDATE oidc_states SET consumed_at = now()
         WHERE state_hash = $1 AND consumed_at IS NULL AND expires_at > now()
         RETURNING id, binding_hash, nonce, code_verifier, tenant_id, user_id, session_kind",
    )
    .bind(token::hash_token(state))
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    let Some((_, binding_hash, nonce, verifier, link_tenant, link_user, kind)) = row else {
        return Err(refused());
    };
    let bound = binding.is_some_and(|b| token::ct_eq(&token::hash_token(b), &binding_hash));
    if !bound {
        return Err(refused());
    }
    let kind = match kind.as_str() {
        "mobile" => SessionKind::Mobile,
        "extension" => SessionKind::Extension,
        "cli" => SessionKind::Cli,
        _ => SessionKind::Web,
    };

    let meta = provider.metadata().await?;
    let id_token = provider.exchange(&meta, code, &verifier).await?;
    let claims = provider.verify(&meta, &id_token, &nonce).await?;
    let issuer = meta.issuer.trim_end_matches('/').to_owned();
    let email = claims.email.as_deref().map(|e| e.trim().to_lowercase());

    let mut tx = db.system().begin().await.map_err(db_err)?;
    let linked: Option<(Uuid, Uuid, Uuid)> = sqlx::query_as(
        "SELECT i.id, i.tenant_id, i.user_id FROM user_identities i WHERE i.issuer = $1 AND i.subject = $2",
    )
    .bind(&issuer)
    .bind(&claims.sub)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;

    if let (Some(tenant), Some(user)) = (link_tenant, link_user) {
        match linked {
            Some((_, _, owner)) if owner == user => {}
            Some(_) => {
                audit_entry(
                    &mut tx,
                    Some(tenant),
                    Some(user),
                    "auth.oidc.link",
                    "denied",
                    meta_req,
                    "taken",
                )
                .await?;
                tx.commit().await.map_err(db_err)?;
                return Err(Error::new(
                    ErrorKind::Conflict,
                    "This account at the provider is already linked to another person.",
                ));
            }
            None => insert_identity(&mut tx, tenant, user, &issuer, &claims.sub, email.as_deref()).await?,
        }
        audit_entry(
            &mut tx,
            Some(tenant),
            Some(user),
            "auth.oidc.link",
            "success",
            meta_req,
            "",
        )
        .await?;
        tx.commit().await.map_err(db_err)?;
        return Ok(Completed::Linked);
    }

    let (tenant, user, first_admin) = match linked {
        Some((id, tenant, user)) => {
            sqlx::query("UPDATE user_identities SET last_used_at = now(), email = $2 WHERE id = $1")
                .bind(id)
                .bind(email.as_deref())
                .execute(&mut *tx)
                .await
                .map_err(db_err)?;
            (tenant, user, false)
        }
        None => {
            let who = Newcomer {
                issuer: &issuer,
                subject: &claims.sub,
                email: email.as_deref(),
                email_verified: claims.email_verified == Some(true),
                name: claims.name.as_deref(),
                given_name: claims.given_name.as_deref(),
                family_name: claims.family_name.as_deref(),
                locale: claims.locale.as_deref(),
            };
            let Some(found) = admit(&mut tx, &provider.cfg, &who, meta_req).await? else {
                audit_entry(
                    &mut tx,
                    None,
                    None,
                    "auth.oidc.login",
                    "failure",
                    meta_req,
                    "no_account",
                )
                .await?;
                tx.commit().await.map_err(db_err)?;
                return Ok(Completed::NoAccount);
            };
            found
        }
    };

    let (disabled, totp): (bool, bool) = sqlx::query_as(
        "SELECT u.disabled_at IS NOT NULL,
                EXISTS (SELECT 1 FROM user_totp t WHERE t.id = u.id AND t.confirmed_at IS NOT NULL)
         FROM users u WHERE u.id = $1",
    )
    .bind(user)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    if disabled {
        audit_entry(
            &mut tx,
            Some(tenant),
            Some(user),
            "auth.oidc.login",
            "denied",
            meta_req,
            "disabled",
        )
        .await?;
        tx.commit().await.map_err(db_err)?;
        return Err(refused());
    }
    if totp {
        let challenge = crate::mfa::start_challenge(&mut tx, tenant, user, kind, meta_req).await?;
        audit_entry(
            &mut tx,
            Some(tenant),
            Some(user),
            "auth.second_factor_requested",
            "success",
            meta_req,
            "oidc",
        )
        .await?;
        tx.commit().await.map_err(db_err)?;
        return Ok(Completed::SecondFactor { challenge, kind });
    }
    let session = session::issue_in(&mut tx, tenant, user, kind, ttls.for_kind(kind), meta_req).await?;
    audit_entry(
        &mut tx,
        Some(tenant),
        Some(user),
        "auth.oidc.login",
        "success",
        meta_req,
        "",
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Completed::SignedIn {
        session,
        kind,
        first_admin,
    })
}

/// What the provider said about someone no account is linked to.
struct Newcomer<'a> {
    issuer: &'a str,
    subject: &'a str,
    /// Trimmed and lower case.
    email: Option<&'a str>,
    email_verified: bool,
    name: Option<&'a str>,
    given_name: Option<&'a str>,
    family_name: Option<&'a str>,
    locale: Option<&'a str>,
}

/// Finds or creates the account of someone no account is linked to yet: `(tenant, user, whether
/// they were just made the first administrator)`, or `None` when they have no account here.
///
/// In order: an existing account with the same verified address, when the operator allows linking
/// by email; the first administrator, on an instance nobody set up, for the subject the operator
/// named; a regular account, on an instance that is set up, when the operator lets the provider
/// create them and the address is verified and free.
async fn admit(
    tx: &mut Tx,
    cfg: &OidcConfig,
    who: &Newcomer<'_>,
    meta: &SessionMeta,
) -> Result<Option<(Uuid, Uuid, bool)>, Error> {
    if let (Some(email), true, true) = (who.email, who.email_verified, cfg.link_by_email) {
        let existing: Option<(Uuid, Uuid)> =
            sqlx::query_as("SELECT tenant_id, id FROM users WHERE email = $1")
                .bind(email)
                .fetch_optional(&mut **tx)
                .await
                .map_err(db_err)?;
        if let Some((tenant, user)) = existing {
            insert_identity(tx, tenant, user, who.issuer, who.subject, Some(email)).await?;
            audit_entry(
                tx,
                Some(tenant),
                Some(user),
                "auth.oidc.link",
                "success",
                meta,
                "verified_email",
            )
            .await?;
            return Ok(Some((tenant, user, false)));
        }
    }

    let is_owner = cfg.owner_subject.as_deref() == Some(who.subject);
    if !is_owner && !cfg.create_accounts {
        return Ok(None);
    }
    // users.email is required: without a usable address there is no account to create.
    let Some(email) = who.email.and_then(|e| validate::email(e).ok()) else {
        return Ok(None);
    };
    // One at a time, with setup: two first sign-ins at once must not create two instances.
    bootstrap::lock(tx).await?;
    let raced: Option<(Uuid, Uuid)> =
        sqlx::query_as("SELECT tenant_id, user_id FROM user_identities WHERE issuer = $1 AND subject = $2")
            .bind(who.issuer)
            .bind(who.subject)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?;
    if let Some((tenant, user)) = raced {
        return Ok(Some((tenant, user, false)));
    }
    let name = name_of(who, &email);
    let locale = who
        .locale
        .and_then(|l| l.split(['-', '_']).next())
        .and_then(|l| validate::locale(l).ok())
        .unwrap_or_else(|| "en".to_owned());
    // The instance's tenant is the one of its owner, as for an invitation.
    let home: Option<Uuid> = sqlx::query_scalar(
        "SELECT u.tenant_id FROM users u JOIN roles r ON r.id = u.role_id
         ORDER BY r.key IS NOT DISTINCT FROM 'owner' DESC, u.created_at, u.id LIMIT 1",
    )
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;

    let Some(tenant) = home else {
        // Nobody is set up: only the subject the operator named may come in, as the administrator.
        if !is_owner {
            return Ok(None);
        }
        // A setup link handed out earlier must not create a second administrator's instance.
        sqlx::query(
            "UPDATE bootstrap_tokens SET expires_at = now() WHERE used_at IS NULL AND expires_at > now()",
        )
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
        let ids = bootstrap::insert_first_admin(tx, &email, &name, &locale, "UTC", None).await?;
        insert_identity(
            tx,
            ids.tenant_id,
            ids.user_id,
            who.issuer,
            who.subject,
            Some(&email),
        )
        .await?;
        audit_entry(
            tx,
            Some(ids.tenant_id),
            Some(ids.user_id),
            "bootstrap.complete",
            "success",
            meta,
            "oidc_owner",
        )
        .await?;
        return Ok(Some((ids.tenant_id, ids.user_id, true)));
    };

    // The instance is set up: being the named owner gives nothing any more.
    if !cfg.create_accounts || !who.email_verified {
        return Ok(None);
    }
    let taken: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE email = $1)")
        .bind(&email)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    if taken {
        return Ok(None);
    }
    let user = bragnan_core::ids::new_id();
    sqlx::query(
        "INSERT INTO users (id, tenant_id, email, first_name, last_name, locale, timezone)
         VALUES ($1, $2, $3, $4, $5, $6, 'UTC')",
    )
    .bind(user)
    .bind(tenant)
    .bind(&email)
    .bind(name.first())
    .bind(name.last())
    .bind(&locale)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    bootstrap::create_personal_space(
        tx,
        tenant,
        user,
        bragnan_core::ids::new_id(),
        bragnan_core::ids::new_id(),
    )
    .await?;
    insert_identity(tx, tenant, user, who.issuer, who.subject, Some(&email)).await?;
    audit_entry(
        tx,
        Some(tenant),
        Some(user),
        "auth.oidc.account_created",
        "success",
        meta,
        "",
    )
    .await?;
    Ok(Some((tenant, user, false)))
}

/// The name of a new account: the first and last names the provider gives, else the whole name it gives, else the
/// part of the address before the @.
fn name_of(who: &Newcomer<'_>, email: &str) -> PersonName {
    let fit = |raw: &str| -> String {
        let kept: String = raw.chars().filter(|c| !c.is_control()).collect();
        kept.trim().chars().take(120).collect()
    };
    let given = who.given_name.map(fit).filter(|n| !n.is_empty());
    given
        .and_then(|first| PersonName::new(&first, &fit(who.family_name.unwrap_or_default())).ok())
        .or_else(|| PersonName::split(&fit(who.name?)).ok())
        .or_else(|| PersonName::split(&fit(email.split('@').next()?)).ok())
        .or_else(|| PersonName::split(&fit(email)).ok())
        .expect("an address that was checked is not empty")
}

async fn insert_identity(
    tx: &mut Tx,
    tenant: Uuid,
    user: Uuid,
    issuer: &str,
    subject: &str,
    email: Option<&str>,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO user_identities (id, tenant_id, user_id, issuer, subject, email, last_used_at)
         VALUES ($1, $2, $3, $4, $5, $6, now())",
    )
    .bind(bragnan_core::ids::new_id())
    .bind(tenant)
    .bind(user)
    .bind(issuer)
    .bind(subject)
    .bind(email)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

async fn audit_entry(
    tx: &mut Tx,
    tenant: Option<Uuid>,
    user: Option<Uuid>,
    action: &'static str,
    outcome: &'static str,
    meta: &SessionMeta,
    reason: &str,
) -> Result<(), Error> {
    audit(
        tx,
        AuditEntry {
            tenant_id: tenant,
            actor_type: if user.is_some() { "user" } else { "anonymous" },
            actor_id: user,
            ip: meta.ip.clone(),
            request_id: meta.request_id.clone(),
            metadata: if reason.is_empty() {
                serde_json::json!({})
            } else {
                serde_json::json!({ "reason": reason })
            },
            ..AuditEntry::new(action, outcome)
        },
    )
    .await
}

/// The caller's linked provider accounts.
pub async fn list(tx: &mut Tx, scope: Scope) -> Result<Vec<LinkedIdentity>, Error> {
    sqlx::query_as(
        "SELECT id, email::text AS email, created_at, last_used_at FROM user_identities
         WHERE user_id = $1 ORDER BY created_at",
    )
    .bind(scope.user_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// Removes a link; the password (and any second factor) keep working.
pub async fn unlink(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<(), Error> {
    let n = sqlx::query("DELETE FROM user_identities WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?
        .rows_affected();
    if n == 0 {
        return Err(Error::not_found());
    }
    audit(
        tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("identity"),
            target_id: Some(id.to_string()),
            ..AuditEntry::new("auth.oidc.unlink", "success")
        },
    )
    .await
}

#[doc(hidden)]
pub mod testing {
    //! Lets tests check ID-token verification without a provider.
    use super::*;

    pub fn verify(
        jwt: &str,
        jwks: &serde_json::Value,
        issuer: &str,
        client_id: &str,
        nonce: &str,
        now: i64,
    ) -> Result<String, String> {
        let keys: Jwks = serde_json::from_value(jwks.clone()).map_err(|e| e.to_string())?;
        let meta = Metadata {
            issuer: issuer.into(),
            authorization_endpoint: String::new(),
            token_endpoint: String::new(),
            jwks_uri: String::new(),
        };
        verify_id_token(jwt, &keys.keys, &meta, client_id, nonce, now)
            .map(|c| c.sub)
            .map_err(|e| format!("{e:?}"))
    }
}

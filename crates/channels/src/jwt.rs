//! JSON Web Tokens signed with RS256 (ADR-0103): checking the ones Microsoft and Google put on
//! their webhook calls, against the keys they publish, and signing the one a Google service
//! account sends for its access token.

use std::time::{Duration, Instant};

use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{
    RSA_PKCS1_2048_8192_SHA256, RSA_PKCS1_SHA256, RsaKeyPair, RsaPublicKeyComponents,
};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use bragnan_core::error::{Error, ErrorKind};
use serde::Deserialize;
use serde_json::Value;
use tokio::sync::Mutex;
use zeroize::Zeroizing;

use crate::{Api, unavailable};

/// Keys are fetched again after this long (Microsoft asks for at least once a day).
const KEEP: Duration = Duration::from_secs(12 * 3600);
/// A key id that is not known yet makes them fetched again, at most this often.
const RETRY: Duration = Duration::from_secs(300);
/// The difference allowed between the clocks, in seconds.
pub(crate) const SKEW: i64 = 300;
/// Longest token read.
const MAX_TOKEN: usize = 16 * 1024;

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct Jwk {
    #[serde(default)]
    kid: Option<String>,
    #[serde(default)]
    kty: String,
    #[serde(default)]
    n: Option<String>,
    #[serde(default)]
    e: Option<String>,
    /// The channels a Bot Framework key may sign for (`msteams`).
    #[serde(default)]
    pub endorsements: Vec<String>,
}

/// The keys a service signs its tokens with, fetched when needed and kept a while.
pub(crate) struct KeySet {
    url: String,
    /// `url` is an OpenID configuration, whose `jwks_uri` names the keys.
    openid: bool,
    cache: Mutex<(Vec<Jwk>, Option<Instant>)>,
}

fn refused() -> Error {
    Error::new(ErrorKind::Unauthenticated, "Invalid or missing token.")
}

fn json_part(part: &str) -> Result<Value, Error> {
    let bytes = URL_SAFE_NO_PAD
        .decode(part.trim_end_matches('='))
        .map_err(|_| refused())?;
    serde_json::from_slice(&bytes).map_err(|_| refused())
}

async fn get_json(url: &str) -> Result<Value, Error> {
    let api = Api::new(url, Duration::from_secs(15))?;
    let res = api
        .client()
        .await?
        .get(api.url(""))
        .send()
        .await
        .map_err(|_| unavailable("The signing keys"))?;
    if !res.status().is_success() {
        return Err(unavailable("The signing keys"));
    }
    res.json().await.map_err(|_| unavailable("The signing keys"))
}

impl KeySet {
    /// A JSON Web Key Set.
    pub(crate) fn jwks(url: &str) -> Self {
        Self {
            url: url.to_owned(),
            openid: false,
            cache: Mutex::new((Vec::new(), None)),
        }
    }

    /// An OpenID configuration, whose `jwks_uri` names the keys.
    pub(crate) fn openid(url: &str) -> Self {
        Self {
            openid: true,
            ..Self::jwks(url)
        }
    }

    /// Keys given as they are (tests).
    #[cfg(test)]
    pub(crate) fn fixed(keys: Value) -> Self {
        let keys: Vec<Jwk> = serde_json::from_value(keys["keys"].clone()).unwrap_or_default();
        Self {
            url: String::new(),
            openid: false,
            cache: Mutex::new((keys, Some(Instant::now() + Duration::from_secs(365 * 86_400)))),
        }
    }

    async fn fetch(&self) -> Result<Vec<Jwk>, Error> {
        let mut url = self.url.clone();
        if self.openid {
            let meta = get_json(&url).await?;
            url = meta["jwks_uri"]
                .as_str()
                .filter(|u| u.starts_with("https://") || self.url.starts_with("http://"))
                .ok_or_else(|| unavailable("The signing keys"))?
                .to_owned();
        }
        let set = get_json(&url).await?;
        serde_json::from_value(set["keys"].clone()).map_err(|_| unavailable("The signing keys"))
    }

    async fn keys(&self, kid: Option<&str>) -> Result<Vec<Jwk>, Error> {
        let mut cache = self.cache.lock().await;
        let since = |d: Duration| cache.1.is_none_or(|at| at.elapsed() > d);
        let unknown = kid.is_some_and(|k| !cache.0.iter().any(|j| j.kid.as_deref() == Some(k)));
        if since(KEEP) || (unknown && since(RETRY)) {
            match self.fetch().await {
                Ok(keys) => *cache = (keys, Some(Instant::now())),
                Err(e) if cache.0.is_empty() => return Err(e),
                // The keys already known still check tokens; they are fetched again later.
                Err(_) => cache.1 = Some(Instant::now()),
            }
        }
        Ok(cache.0.clone())
    }

    /// The claims of a token signed by one of the keys, with that key, when it has not expired
    /// (`now` in seconds since 1970). The caller checks who issued it and for whom.
    pub(crate) async fn verify(&self, token: &str, now: i64) -> Result<(Value, Jwk), Error> {
        if token.len() > MAX_TOKEN {
            return Err(refused());
        }
        let mut parts = token.split('.');
        let (Some(head), Some(body), Some(sig), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(refused());
        };
        let header = json_part(head)?;
        if header["alg"].as_str() != Some("RS256") {
            return Err(refused());
        }
        let kid = header["kid"].as_str();
        let sig = URL_SAFE_NO_PAD
            .decode(sig.trim_end_matches('='))
            .map_err(|_| refused())?;
        let signed = &token[..head.len() + 1 + body.len()];
        let keys = self.keys(kid).await?;
        let key = keys
            .into_iter()
            .filter(|k| k.kty == "RSA" && (kid.is_none() || k.kid.as_deref() == kid))
            .find(|k| signed_by(k, signed.as_bytes(), &sig))
            .ok_or_else(refused)?;
        let claims = json_part(body)?;
        let fresh = claims["exp"].as_i64().is_some_and(|exp| exp + SKEW > now)
            && claims["nbf"].as_i64().is_none_or(|nbf| nbf - SKEW <= now);
        if !fresh {
            return Err(refused());
        }
        Ok((claims, key))
    }
}

fn signed_by(key: &Jwk, message: &[u8], sig: &[u8]) -> bool {
    let decode = |v: &Option<String>| {
        v.as_deref()
            .and_then(|v| URL_SAFE_NO_PAD.decode(v.trim_end_matches('=')).ok())
    };
    let (Some(n), Some(e)) = (decode(&key.n), decode(&key.e)) else {
        return false;
    };
    RsaPublicKeyComponents { n: &n[..], e: &e[..] }
        .verify(&RSA_PKCS1_2048_8192_SHA256, message, sig)
        .is_ok()
}

/// The private key of a PEM in PKCS #8 (`PRIVATE KEY`, what Google gives).
pub(crate) fn private_key(pem: &str) -> Option<RsaKeyPair> {
    // The frame's label is read, as `bragnan_github`'s reader does: PKCS #8 only.
    let rest = &pem[pem.find("-----BEGIN ")? + 11..];
    let label_end = rest.find("-----")?;
    let label = &rest[..label_end];
    if label != "PRIVATE KEY" {
        return None;
    }
    let rest = &rest[label_end + 5..];
    let end = rest.find(&format!("-----END {label}-----"))?;
    let body = Zeroizing::new(
        rest[..end]
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>(),
    );
    let der = Zeroizing::new(STANDARD.decode(body.as_bytes()).ok()?);
    RsaKeyPair::from_pkcs8(&der).ok()
}

/// A token with these claims, signed with `key` (RS256).
pub(crate) fn sign(key: &RsaKeyPair, claims: &Value) -> Result<Zeroizing<String>, Error> {
    let header = URL_SAFE_NO_PAD.encode(br#"{"alg":"RS256","typ":"JWT"}"#);
    let input = format!("{header}.{}", URL_SAFE_NO_PAD.encode(claims.to_string()));
    let mut signature = vec![0u8; key.public_modulus_len()];
    key.sign(
        &RSA_PKCS1_SHA256,
        &SystemRandom::new(),
        input.as_bytes(),
        &mut signature,
    )
    .map_err(Error::internal)?;
    Ok(Zeroizing::new(format!(
        "{input}.{}",
        URL_SAFE_NO_PAD.encode(signature)
    )))
}

/// A key pair and its JSON Web Key Set, for tests of the chat apps that check tokens.
#[cfg(test)]
pub(crate) mod test_keys {
    use aws_lc_rs::encoding::AsDer;
    use aws_lc_rs::rsa::KeySize;
    use aws_lc_rs::signature::KeyPair;

    use super::*;

    pub(crate) fn pair() -> RsaKeyPair {
        RsaKeyPair::generate(KeySize::Rsa2048).unwrap_or_else(|e| panic!("{e}"))
    }

    pub(crate) fn pem(key: &RsaKeyPair) -> String {
        let der = key.as_der().unwrap_or_else(|e| panic!("{e}"));
        format!(
            "-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n",
            STANDARD.encode(der.as_ref())
        )
    }

    pub(crate) fn jwks(key: &RsaKeyPair, kid: &str, endorsements: &[&str]) -> Value {
        let public = key.public_key();
        let b64 = |b: &[u8]| URL_SAFE_NO_PAD.encode(b);
        serde_json::json!({ "keys": [{
            "kty": "RSA", "kid": kid, "use": "sig",
            "n": b64(public.modulus().big_endian_without_leading_zero()),
            "e": b64(public.exponent().big_endian_without_leading_zero()),
            "endorsements": endorsements,
        }] })
    }

    pub(crate) fn token(key: &RsaKeyPair, kid: &str, claims: &Value) -> String {
        let header = URL_SAFE_NO_PAD.encode(serde_json::json!({ "alg": "RS256", "kid": kid }).to_string());
        let input = format!("{header}.{}", URL_SAFE_NO_PAD.encode(claims.to_string()));
        let mut signature = vec![0u8; key.public_modulus_len()];
        key.sign(
            &RSA_PKCS1_SHA256,
            &SystemRandom::new(),
            input.as_bytes(),
            &mut signature,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        format!("{input}.{}", URL_SAFE_NO_PAD.encode(signature))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::test_keys::*;
    use super::*;

    #[tokio::test]
    async fn only_a_fresh_token_signed_by_a_known_key_passes() {
        let key = pair();
        let other = pair();
        let keys = KeySet::fixed(jwks(&key, "k1", &["msteams"]));
        let now = 1_800_000_000;
        let claims = json!({ "iss": "me", "exp": now + 600, "nbf": now - 10 });
        let (got, jwk) = keys
            .verify(&token(&key, "k1", &claims), now)
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(got["iss"], "me");
        assert_eq!(jwk.endorsements, ["msteams"]);
        // Signed by another key, under a known or unknown key id.
        assert!(keys.verify(&token(&other, "k1", &claims), now).await.is_err());
        // Expired, or not valid yet, beyond the allowed clock difference.
        let late = json!({ "exp": now - SKEW - 1 });
        assert!(keys.verify(&token(&key, "k1", &late), now).await.is_err());
        let early = json!({ "exp": now + 600, "nbf": now + SKEW + 60 });
        assert!(keys.verify(&token(&key, "k1", &early), now).await.is_err());
        // Changed after signing, or not RS256.
        let good = token(&key, "k1", &claims);
        let mut parts: Vec<&str> = good.split('.').collect();
        let forged = URL_SAFE_NO_PAD.encode(json!({ "iss": "evil", "exp": now + 600 }).to_string());
        parts[1] = &forged;
        assert!(keys.verify(&parts.join("."), now).await.is_err());
        let none = format!(
            "{}.{}.",
            URL_SAFE_NO_PAD.encode(br#"{"alg":"none"}"#),
            URL_SAFE_NO_PAD.encode(claims.to_string())
        );
        assert!(keys.verify(&none, now).await.is_err());
        assert!(keys.verify("not a token", now).await.is_err());
    }

    #[test]
    fn a_signed_token_reads_back() {
        let key = pair();
        let back = private_key(&pem(&key)).unwrap_or_else(|| panic!("the PEM reads back"));
        let jwt = sign(&back, &json!({ "iss": "sa@example.iam.gserviceaccount.com" }))
            .unwrap_or_else(|e| panic!("{e}"));
        let keys = KeySet::fixed(jwks(&key, "k", &[]));
        // The token has no `exp`: refused as such, but only after its signature was checked.
        let mut parts = jwt.split('.');
        let (h, b, s) = (parts.next(), parts.next(), parts.next());
        assert!(h.is_some() && b.is_some() && s.is_some());
        let sig = URL_SAFE_NO_PAD.decode(s.unwrap_or_default()).unwrap_or_default();
        let signed = format!("{}.{}", h.unwrap_or_default(), b.unwrap_or_default());
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap_or_else(|e| panic!("{e}"));
        let all = rt.block_on(keys.keys(None)).unwrap_or_default();
        assert!(signed_by(&all[0], signed.as_bytes(), &sig));
        assert!(private_key("-----BEGIN PRIVATE KEY-----\nnope\n-----END PRIVATE KEY-----").is_none());
    }
}

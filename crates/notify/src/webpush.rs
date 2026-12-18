//! Web Push (RFC 8030) with message encryption (RFC 8291, `aes128gcm`) and VAPID (RFC 8292).
//!
//! The payload is encrypted for the browser's key: the push service only relays ciphertext. Every
//! request goes through the egress guard (public HTTPS endpoints only, no redirects).

use std::time::Duration;

use aws_lc_rs::{
    aead, agreement, hkdf,
    rand::{SecureRandom, SystemRandom},
    signature::{self, EcdsaKeyPair, KeyPair},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_net::{Policy, reqwest};
use sha2::{Digest, Sha256};

/// Record size advertised in the header; the payload always fits one record.
const RECORD_SIZE: u32 = 4096;
/// Largest plaintext accepted (record size minus header, padding delimiter and tag, with margin).
pub const MAX_PAYLOAD: usize = 3800;

fn crypto_err() -> Error {
    Error::new(ErrorKind::Internal, "push encryption failed")
}

struct Len(usize);
impl hkdf::KeyType for Len {
    fn len(&self) -> usize {
        self.0
    }
}

fn hkdf_expand(salt: &[u8], ikm: &[u8], info: &[u8], len: usize) -> Result<Vec<u8>, Error> {
    let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, salt).extract(ikm);
    let mut out = vec![0u8; len];
    prk.expand(&[info], Len(len))
        .and_then(|okm| okm.fill(&mut out))
        .map_err(|_| crypto_err())?;
    Ok(out)
}

/// Keys derived for one message (RFC 8291 §3.3–3.4).
fn derive(
    ecdh_secret: &[u8],
    auth: &[u8],
    ua_public: &[u8],
    as_public: &[u8],
    salt: &[u8],
) -> Result<(Vec<u8>, Vec<u8>), Error> {
    let mut key_info = Vec::with_capacity(14 + 65 + 65);
    key_info.extend_from_slice(b"WebPush: info\0");
    key_info.extend_from_slice(ua_public);
    key_info.extend_from_slice(as_public);
    let ikm = hkdf_expand(auth, ecdh_secret, &key_info, 32)?;
    let cek = hkdf_expand(salt, &ikm, b"Content-Encoding: aes128gcm\0", 16)?;
    let nonce = hkdf_expand(salt, &ikm, b"Content-Encoding: nonce\0", 12)?;
    Ok((cek, nonce))
}

/// Encrypts `plaintext` for a subscription (`ua_public`: 65-byte point, `auth`: 16 bytes) with
/// the given sender key and salt. Returns the `aes128gcm` body: header then one record.
pub fn encrypt_with(
    sender: &agreement::PrivateKey,
    salt: &[u8; 16],
    ua_public: &[u8],
    auth: &[u8],
    plaintext: &[u8],
) -> Result<Vec<u8>, Error> {
    if plaintext.len() > MAX_PAYLOAD || ua_public.len() != 65 || auth.len() != 16 {
        return Err(Error::new(ErrorKind::BadRequest, "invalid push message"));
    }
    let as_public = sender.compute_public_key().map_err(|_| crypto_err())?;
    let as_public = as_public.as_ref().to_vec();
    let peer = agreement::UnparsedPublicKey::new(&agreement::ECDH_P256, ua_public);
    let secret = agreement::agree(sender, peer, crypto_err(), |s| Ok(s.to_vec()))?;
    let (cek, nonce) = derive(&secret, auth, ua_public, &as_public, salt)?;

    let key =
        aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_128_GCM, &cek).map_err(|_| crypto_err())?);
    let nonce: [u8; 12] = nonce.try_into().map_err(|_| crypto_err())?;
    let mut record = Vec::with_capacity(plaintext.len() + 17);
    record.extend_from_slice(plaintext);
    record.push(2); // last-record delimiter, no extra padding
    key.seal_in_place_append_tag(
        aead::Nonce::assume_unique_for_key(nonce),
        aead::Aad::empty(),
        &mut record,
    )
    .map_err(|_| crypto_err())?;

    let mut body = Vec::with_capacity(16 + 4 + 1 + 65 + record.len());
    body.extend_from_slice(salt);
    body.extend_from_slice(&RECORD_SIZE.to_be_bytes());
    body.push(65);
    body.extend_from_slice(&as_public);
    body.extend_from_slice(&record);
    Ok(body)
}

/// Encrypts with a fresh sender key and salt (the normal path).
pub fn encrypt(ua_public: &[u8], auth: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, Error> {
    let sender = agreement::PrivateKey::generate(&agreement::ECDH_P256).map_err(|_| crypto_err())?;
    let mut salt = [0u8; 16];
    SystemRandom::new().fill(&mut salt).map_err(|_| crypto_err())?;
    encrypt_with(&sender, &salt, ua_public, auth, plaintext)
}

/// The instance's VAPID key pair (ECDSA P-256).
pub struct Vapid {
    key: EcdsaKeyPair,
}

impl Vapid {
    /// A new key pair, as PKCS#8 bytes to be sealed and stored.
    pub fn generate_pkcs8() -> Result<Vec<u8>, Error> {
        EcdsaKeyPair::generate_pkcs8(&signature::ECDSA_P256_SHA256_FIXED_SIGNING, &SystemRandom::new())
            .map(|d| d.as_ref().to_vec())
            .map_err(|_| crypto_err())
    }

    pub fn from_pkcs8(pkcs8: &[u8]) -> Result<Self, Error> {
        EcdsaKeyPair::from_pkcs8(&signature::ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8)
            .map(|key| Self { key })
            .map_err(|_| crypto_err())
    }

    /// Uncompressed public point (65 bytes): the browser's `applicationServerKey`.
    pub fn public_key(&self) -> Vec<u8> {
        self.key.public_key().as_ref().to_vec()
    }

    /// `Authorization` header value for a push service origin (`https://host[:port]`).
    pub fn authorization(&self, audience: &str, contact: &str, now_unix: i64) -> Result<String, Error> {
        let header = B64.encode(br#"{"typ":"JWT","alg":"ES256"}"#);
        let claims = serde_json::json!({ "aud": audience, "exp": now_unix + 12 * 3600, "sub": contact });
        let claims = B64.encode(claims.to_string());
        let signing_input = format!("{header}.{claims}");
        let sig = self
            .key
            .sign(&SystemRandom::new(), signing_input.as_bytes())
            .map_err(|_| crypto_err())?;
        Ok(format!(
            "vapid t={signing_input}.{}, k={}",
            B64.encode(sig.as_ref()),
            B64.encode(self.public_key())
        ))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Urgency {
    Low,
    Normal,
    High,
}

/// What happened to one push request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Delivered,
    /// The subscription no longer exists (404/410): remove it.
    Gone,
    /// Try again later (rate limited, server error, network).
    Retry(&'static str),
    /// Will not work by retrying (rejected endpoint, bad request).
    Failed(&'static str),
}

/// A `Topic` header (≤ 32 URL-safe characters) from a grouping key: a newer message with the same
/// topic replaces an undelivered older one on the push service.
pub fn topic(group_key: &str) -> String {
    let digest = Sha256::digest(group_key.as_bytes());
    B64.encode(&digest[..24])
}

pub struct Message<'a> {
    pub endpoint: &'a str,
    pub p256dh: &'a [u8],
    pub auth: &'a [u8],
    pub payload: &'a [u8],
    pub urgency: Urgency,
    pub topic: Option<String>,
    pub ttl_secs: u32,
}

/// Sends one encrypted message; returns what happened and the status the push service answered
/// with. `policy` is `PublicOnly` in production; tests use a local server.
pub async fn send(vapid: &Vapid, contact: &str, policy: Policy, m: &Message<'_>) -> (Outcome, Option<u16>) {
    let Ok(url) = bragnan_net::validate_url(m.endpoint) else {
        return (Outcome::Failed("invalid_endpoint"), None);
    };
    let audience = url.origin().ascii_serialization();
    let Ok(body) = encrypt(m.p256dh, m.auth, m.payload) else {
        return (Outcome::Failed("encryption"), None);
    };
    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    let Ok(authorization) = vapid.authorization(&audience, contact, now) else {
        return (Outcome::Failed("signature"), None);
    };
    let client = match bragnan_net::client_for(&url, policy, Duration::from_secs(15)).await {
        Ok(c) => c,
        Err(bragnan_net::NetError::Unresolvable) => return (Outcome::Retry("unreachable"), None),
        Err(_) => return (Outcome::Failed("forbidden_endpoint"), None),
    };
    let urgency = match m.urgency {
        Urgency::Low => "low",
        Urgency::Normal => "normal",
        Urgency::High => "high",
    };
    let mut req = client
        .post(url)
        .header("TTL", m.ttl_secs.to_string())
        .header("Content-Encoding", "aes128gcm")
        .header("Content-Type", "application/octet-stream")
        .header("Urgency", urgency)
        .header("Authorization", authorization)
        .body(body);
    if let Some(t) = &m.topic {
        req = req.header("Topic", t.as_str());
    }
    match req.send().await {
        Ok(r) => {
            let status = r.status();
            if !status.is_success() {
                // Apple names the problem with the request; nothing personal is in it.
                let problem = r.json::<serde_json::Value>().await.ok();
                let problem = problem
                    .as_ref()
                    .and_then(|p| p["reason"].as_str())
                    .filter(|p| p.len() <= 60 && p.chars().all(|c| c.is_ascii_alphanumeric()));
                tracing::warn!(
                    service = audience,
                    status = status.as_u16(),
                    problem,
                    "push service refused a message"
                );
            }
            (classify(status), Some(status.as_u16()))
        }
        Err(_) => (Outcome::Retry("unreachable"), None),
    }
}

fn classify(status: reqwest::StatusCode) -> Outcome {
    match status.as_u16() {
        200..=299 => Outcome::Delivered,
        404 | 410 => Outcome::Gone,
        429 => Outcome::Retry("rate_limited"),
        500..=599 => Outcome::Retry("server_error"),
        413 => Outcome::Failed("too_large"),
        401 | 403 => Outcome::Failed("unauthorized"),
        _ => Outcome::Failed("rejected"),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    fn b64(s: &str) -> Vec<u8> {
        B64.decode(s).unwrap()
    }

    /// The receiving side (what a browser does), to check the round trip.
    fn decrypt(ua: &agreement::PrivateKey, auth: &[u8], body: &[u8]) -> Vec<u8> {
        let salt = &body[..16];
        let rs = u32::from_be_bytes(body[16..20].try_into().unwrap());
        assert_eq!(rs, RECORD_SIZE);
        let idlen = body[20] as usize;
        let as_public = &body[21..21 + idlen];
        let ua_public = ua.compute_public_key().unwrap().as_ref().to_vec();
        let peer = agreement::UnparsedPublicKey::new(&agreement::ECDH_P256, as_public);
        let secret = agreement::agree(ua, peer, (), |s| Ok(s.to_vec())).unwrap();
        let (cek, nonce) = derive(&secret, auth, &ua_public, as_public, salt).unwrap();
        let key = aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_128_GCM, &cek).unwrap());
        let mut rec = body[21 + idlen..].to_vec();
        let plain = key
            .open_in_place(
                aead::Nonce::assume_unique_for_key(nonce.try_into().unwrap()),
                aead::Aad::empty(),
                &mut rec,
            )
            .unwrap()
            .to_vec();
        assert_eq!(plain.last(), Some(&2));
        plain[..plain.len() - 1].to_vec()
    }

    #[test]
    fn round_trip() {
        let ua = agreement::PrivateKey::generate(&agreement::ECDH_P256).unwrap();
        let ua_public = ua.compute_public_key().unwrap().as_ref().to_vec();
        let auth = [7u8; 16];
        let body = encrypt(&ua_public, &auth, b"hello").unwrap();
        assert_eq!(decrypt(&ua, &auth, &body), b"hello");
        // A different auth secret cannot decrypt (the tag check fails).
        assert!(encrypt(&ua_public[..64], &auth, b"x").is_err());
    }

    #[test]
    fn rfc8291_appendix_a() {
        let sender = agreement::PrivateKey::from_private_key(
            &agreement::ECDH_P256,
            &b64("yfWPiYE-n46HLnH0KqZOF1fJJU3MYrct3AELtAQ-oRw"),
        )
        .unwrap();
        let ua_public =
            b64("BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4");
        let auth = b64("BTBZMqHH6r4Tts7J_aSIgg");
        let salt: [u8; 16] = b64("DGv6ra1nlYgDCS1FRnbzlw").try_into().unwrap();
        let body = encrypt_with(
            &sender,
            &salt,
            &ua_public,
            &auth,
            b"When I grow up, I want to be a watermelon",
        )
        .unwrap();
        assert_eq!(
            B64.encode(body),
            "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN"
        );
    }

    #[test]
    fn vapid_token_verifies() {
        let v = Vapid::from_pkcs8(&Vapid::generate_pkcs8().unwrap()).unwrap();
        let h = v
            .authorization("https://push.example", "mailto:a@example.org", 1_000)
            .unwrap();
        let (t, k) = h.trim_start_matches("vapid t=").split_once(", k=").unwrap();
        assert_eq!(b64(k), v.public_key());
        let (input, sig) = t.rsplit_once('.').unwrap();
        signature::UnparsedPublicKey::new(&signature::ECDSA_P256_SHA256_FIXED, v.public_key())
            .verify(input.as_bytes(), &b64(sig))
            .unwrap();
        let claims: serde_json::Value =
            serde_json::from_slice(&b64(input.split('.').nth(1).unwrap())).unwrap();
        assert_eq!(claims["aud"], "https://push.example");
        assert_eq!(claims["exp"], 1_000 + 12 * 3600);
    }

    #[test]
    fn topics_are_short_and_url_safe() {
        let t = topic("task:123");
        assert_eq!(t.len(), 32);
        assert!(
            t.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        );
        assert_eq!(classify(reqwest::StatusCode::GONE), Outcome::Gone);
        assert_eq!(classify(reqwest::StatusCode::CREATED), Outcome::Delivered);
    }
}

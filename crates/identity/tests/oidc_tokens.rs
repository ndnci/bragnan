//! ID-token verification (B-009): algorithms, keys and claims.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, Ed25519KeyPair, KeyPair};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use bragnan_identity::oidc::testing::verify;
use serde_json::{Value, json};

const ISS: &str = "https://id.example";
const AUD: &str = "bragnan";
const NOW: i64 = 1_800_000_000;

fn b64(v: &Value) -> String {
    URL_SAFE_NO_PAD.encode(v.to_string())
}

fn claims() -> Value {
    json!({ "iss": ISS, "aud": AUD, "sub": "person-1", "exp": NOW + 300, "iat": NOW, "nonce": "n1" })
}

struct Keys {
    ec: EcdsaKeyPair,
    ed: Ed25519KeyPair,
    jwks: Value,
}

fn keys() -> Keys {
    let ec = EcdsaKeyPair::generate(&ECDSA_P256_SHA256_FIXED_SIGNING).unwrap();
    let ed = Ed25519KeyPair::generate().unwrap();
    let p = ec.public_key().as_ref().to_vec();
    let jwks = json!({ "keys": [
        { "kty": "EC", "crv": "P-256", "kid": "ec", "x": URL_SAFE_NO_PAD.encode(&p[1..33]), "y": URL_SAFE_NO_PAD.encode(&p[33..]) },
        { "kty": "OKP", "crv": "Ed25519", "kid": "ed", "x": URL_SAFE_NO_PAD.encode(ed.public_key().as_ref()) },
    ]});
    Keys { ec, ed, jwks }
}

fn es256(k: &Keys, kid: &str, c: &Value) -> String {
    let msg = format!("{}.{}", b64(&json!({ "alg": "ES256", "kid": kid })), b64(c));
    let sig = k.ec.sign(&SystemRandom::new(), msg.as_bytes()).unwrap();
    format!("{msg}.{}", URL_SAFE_NO_PAD.encode(sig.as_ref()))
}

fn eddsa(k: &Keys, c: &Value) -> String {
    let msg = format!("{}.{}", b64(&json!({ "alg": "EdDSA", "kid": "ed" })), b64(c));
    format!(
        "{msg}.{}",
        URL_SAFE_NO_PAD.encode(k.ed.sign(msg.as_bytes()).as_ref())
    )
}

fn check(k: &Keys, jwt: &str) -> Result<String, String> {
    verify(jwt, &k.jwks, ISS, AUD, "n1", NOW)
}

#[test]
fn accepts_es256_and_eddsa() {
    let k = keys();
    assert_eq!(check(&k, &es256(&k, "ec", &claims())), Ok("person-1".into()));
    assert_eq!(check(&k, &eddsa(&k, &claims())), Ok("person-1".into()));
}

#[test]
fn refuses_forged_or_unsigned_tokens() {
    let k = keys();
    let good = es256(&k, "ec", &claims());
    let (head, rest) = good.split_once('.').unwrap();
    let (_, sig) = rest.split_once('.').unwrap();
    // Payload swapped under a valid signature.
    let mut other = claims();
    other["sub"] = json!("admin");
    assert_eq!(
        check(&k, &format!("{head}.{}.{sig}", b64(&other))),
        Err("Signature".into())
    );
    // `none` and HMAC are never accepted.
    let none = format!("{}.{}.", b64(&json!({ "alg": "none" })), b64(&claims()));
    assert_eq!(check(&k, &none), Err("Algorithm".into()));
    let hs = format!(
        "{}.{}.{sig}",
        b64(&json!({ "alg": "HS256", "kid": "ec" })),
        b64(&claims())
    );
    assert_eq!(check(&k, &hs), Err("Algorithm".into()));
    // A key id the provider does not publish, or a key of another type.
    assert_eq!(
        check(&k, &es256(&k, "missing", &claims())),
        Err("UnknownKey".into())
    );
    assert_eq!(check(&k, &es256(&k, "ed", &claims())), Err("UnknownKey".into()));
    assert_eq!(check(&k, "not-a-token"), Err("Malformed".into()));
}

#[test]
fn checks_issuer_audience_time_and_nonce() {
    let k = keys();
    let with = |key: &str, v: Value| {
        let mut c = claims();
        c[key] = v;
        check(&k, &es256(&k, "ec", &c))
    };
    assert_eq!(with("iss", json!("https://evil.example")), Err("Issuer".into()));
    assert_eq!(with("aud", json!("other")), Err("Audience".into()));
    assert_eq!(with("aud", json!([AUD, "other"])), Err("Audience".into()));
    let mut azp = claims();
    azp["aud"] = json!([AUD, "other"]);
    azp["azp"] = json!(AUD);
    assert_eq!(check(&k, &es256(&k, "ec", &azp)), Ok("person-1".into()));
    assert_eq!(with("exp", json!(NOW - 61)), Err("Expired".into()));
    assert_eq!(
        with("exp", json!(NOW - 30)),
        Ok("person-1".into()),
        "a minute of clock drift"
    );
    assert_eq!(with("iat", json!(NOW + 600)), Err("Expired".into()));
    assert_eq!(with("nonce", json!("n2")), Err("Nonce".into()));
    let mut no_nonce = claims();
    no_nonce.as_object_mut().unwrap().remove("nonce");
    assert_eq!(check(&k, &es256(&k, "ec", &no_nonce)), Err("Nonce".into()));
}

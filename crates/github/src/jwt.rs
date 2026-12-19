//! The app's JSON Web Token (RS256), the way GitHub asks for it: issued a minute in the past for
//! clock drift, valid nine minutes (GitHub allows ten), issued by the app's client id.

use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{KeyPair, RSA_PKCS1_SHA256, RsaKeyPair};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use serde_json::json;
use time::OffsetDateTime;
use zeroize::Zeroizing;

use crate::Failure;

/// The private key from GitHub's PEM: `RSA PRIVATE KEY` (PKCS #1, what GitHub gives) or
/// `PRIVATE KEY` (PKCS #8).
pub(crate) fn key(pem: &str) -> Result<RsaKeyPair, Failure> {
    let (label, body) = pem_body(pem).ok_or(Failure::InvalidResponse)?;
    let der = Zeroizing::new(
        STANDARD
            .decode(body.as_bytes())
            .map_err(|_| Failure::InvalidResponse)?,
    );
    match label.as_str() {
        "RSA PRIVATE KEY" => RsaKeyPair::from_der(&der).map_err(|_| Failure::InvalidResponse),
        "PRIVATE KEY" => RsaKeyPair::from_pkcs8(&der).map_err(|_| Failure::InvalidResponse),
        _ => Err(Failure::InvalidResponse),
    }
}

fn pem_body(pem: &str) -> Option<(String, Zeroizing<String>)> {
    let start = pem.find("-----BEGIN ")?;
    let rest = &pem[start + 11..];
    let label_end = rest.find("-----")?;
    let label = rest[..label_end].to_owned();
    let rest = &rest[label_end + 5..];
    let end = rest.find(&format!("-----END {label}-----"))?;
    let body: String = rest[..end].chars().filter(|c| !c.is_whitespace()).collect();
    Some((label, Zeroizing::new(body)))
}

/// A token to call the API as the app.
pub(crate) fn app_token(
    pem: &str,
    client_id: &str,
    now: OffsetDateTime,
) -> Result<Zeroizing<String>, Failure> {
    let key = key(pem)?;
    let header = URL_SAFE_NO_PAD.encode(json!({ "alg": "RS256", "typ": "JWT" }).to_string());
    let iat = now.unix_timestamp() - 60;
    let claims =
        URL_SAFE_NO_PAD.encode(json!({ "iat": iat, "exp": iat + 600, "iss": client_id }).to_string());
    let signing_input = format!("{header}.{claims}");
    let mut signature = vec![0u8; key.public_modulus_len()];
    key.sign(
        &RSA_PKCS1_SHA256,
        &SystemRandom::new(),
        signing_input.as_bytes(),
        &mut signature,
    )
    .map_err(|_| Failure::InvalidResponse)?;
    Ok(Zeroizing::new(format!(
        "{signing_input}.{}",
        URL_SAFE_NO_PAD.encode(signature)
    )))
}

/// The public key of a PEM, DER-encoded (tests compare it).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn public_key(pem: &str) -> Result<Vec<u8>, Failure> {
    Ok(key(pem)?.public_key().as_ref().to_vec())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use aws_lc_rs::encoding::AsDer;
    use aws_lc_rs::rsa::KeySize;
    use aws_lc_rs::signature::{RSA_PKCS1_2048_8192_SHA256, UnparsedPublicKey};

    use super::*;

    fn pem(label: &str, der: &[u8]) -> String {
        let b64 = STANDARD.encode(der);
        let lines: Vec<&str> = b64
            .as_bytes()
            .chunks(64)
            .map(|c| std::str::from_utf8(c).unwrap())
            .collect();
        format!(
            "-----BEGIN {label}-----\n{}\n-----END {label}-----\n",
            lines.join("\n")
        )
    }

    /// The `RSAPrivateKey` inside a PKCS #8 `PrivateKeyInfo` (its last field, an OCTET STRING).
    fn pkcs1_of(pkcs8: &[u8]) -> Vec<u8> {
        fn header(b: &[u8]) -> (usize, usize) {
            // (length of the header, length of the content)
            if b[1] & 0x80 == 0 {
                (2, b[1] as usize)
            } else {
                let n = (b[1] & 0x7f) as usize;
                let len = b[2..2 + n].iter().fold(0usize, |acc, x| (acc << 8) | *x as usize);
                (2 + n, len)
            }
        }
        let (h, _) = header(pkcs8);
        let mut rest = &pkcs8[h..];
        // version INTEGER, algorithm SEQUENCE, then privateKey OCTET STRING
        for _ in 0..2 {
            let (h, len) = header(rest);
            rest = &rest[h + len..];
        }
        assert_eq!(rest[0], 0x04);
        let (h, len) = header(rest);
        rest[h..h + len].to_vec()
    }

    #[test]
    fn the_app_token_is_signed_with_the_key_github_gave() {
        let generated = aws_lc_rs::rsa::KeyPair::generate(KeySize::Rsa2048).unwrap();
        let pkcs8 = AsDer::<aws_lc_rs::encoding::Pkcs8V1Der>::as_der(&generated).unwrap();
        let pkcs8 = pkcs8.as_ref().to_vec();
        for pem in [
            pem("PRIVATE KEY", &pkcs8),
            pem("RSA PRIVATE KEY", &pkcs1_of(&pkcs8)),
        ] {
            let now = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
            let token = app_token(&pem, "Iv23liExample", now).unwrap();
            let parts: Vec<&str> = token.split('.').collect();
            assert_eq!(parts.len(), 3);
            let claims: serde_json::Value =
                serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[1]).unwrap()).unwrap();
            assert_eq!(claims["iss"], "Iv23liExample");
            assert_eq!(claims["iat"], 1_800_000_000 - 60);
            assert_eq!(claims["exp"], 1_800_000_000 + 540);
            let public = public_key(&pem).unwrap();
            UnparsedPublicKey::new(&RSA_PKCS1_2048_8192_SHA256, &public)
                .verify(
                    format!("{}.{}", parts[0], parts[1]).as_bytes(),
                    &URL_SAFE_NO_PAD.decode(parts[2]).unwrap(),
                )
                .expect("the signature checks with the public key");
        }
        assert_eq!(key("not a key").err(), Some(Failure::InvalidResponse));
        assert!(key(&pem("EC PRIVATE KEY", b"x")).is_err());
    }
}

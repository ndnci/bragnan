//! Time-based one-time passwords (RFC 6238 over RFC 4226).
//!
//! A TOTP secret is given either as a Base32 key or as an `otpauth://totp/...` URI. Codes are
//! computed on the server so the seed never has to leave the vault.

use aws_lc_rs::hmac;
use bragnan_core::error::Error;
use zeroize::Zeroizing;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Algorithm {
    Sha1,
    Sha256,
    Sha512,
}

/// A parsed TOTP configuration. The key is wiped when dropped.
pub struct Totp {
    key: Zeroizing<Vec<u8>>,
    pub algorithm: Algorithm,
    pub digits: u32,
    pub period: u64,
    /// From the URI, when given.
    pub issuer: Option<String>,
    pub account: Option<String>,
}

impl std::fmt::Debug for Totp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Totp")
            .field("algorithm", &self.algorithm)
            .field("digits", &self.digits)
            .field("period", &self.period)
            .finish_non_exhaustive()
    }
}

/// RFC 4648 Base32, case-insensitive, spaces, dashes and padding ignored.
fn base32_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 5 / 8);
    let (mut buffer, mut bits) = (0u32, 0u32);
    for c in s.chars() {
        let v = match c.to_ascii_uppercase() {
            ' ' | '-' | '=' => continue,
            c @ 'A'..='Z' => c as u32 - 'A' as u32,
            c @ '2'..='7' => c as u32 - '2' as u32 + 26,
            _ => return None,
        };
        buffer = (buffer << 5) | v;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    Some(out)
}

fn invalid() -> Error {
    Error::field("fields.secret", "invalid_totp")
}

impl Totp {
    /// Parses a Base32 key or an `otpauth://totp/` URI.
    pub fn parse(input: &str) -> Result<Self, Error> {
        let input = input.trim();
        let mut totp = Totp {
            key: Zeroizing::new(Vec::new()),
            algorithm: Algorithm::Sha1,
            digits: 6,
            period: 30,
            issuer: None,
            account: None,
        };
        if input.len() >= 10 && input[..10].eq_ignore_ascii_case("otpauth://") {
            let url = url::Url::parse(input).map_err(|_| invalid())?;
            if url.host_str() != Some("totp") {
                return Err(invalid());
            }
            let label = url.path().trim_start_matches('/');
            let label = percent_decode(label);
            match label.split_once(':') {
                Some((issuer, account)) => {
                    totp.issuer = Some(issuer.trim().to_owned()).filter(|s| !s.is_empty());
                    totp.account = Some(account.trim().to_owned()).filter(|s| !s.is_empty());
                }
                None => totp.account = Some(label.trim().to_owned()).filter(|s| !s.is_empty()),
            }
            let mut secret = None;
            for (k, v) in url.query_pairs() {
                match k.as_ref() {
                    "secret" => secret = Some(Zeroizing::new(v.into_owned())),
                    "issuer" => totp.issuer = Some(v.into_owned()).filter(|s| !s.is_empty()),
                    "digits" => totp.digits = v.parse().map_err(|_| invalid())?,
                    "period" => totp.period = v.parse().map_err(|_| invalid())?,
                    "algorithm" => {
                        totp.algorithm = match v.to_ascii_uppercase().as_str() {
                            "SHA1" => Algorithm::Sha1,
                            "SHA256" => Algorithm::Sha256,
                            "SHA512" => Algorithm::Sha512,
                            _ => return Err(invalid()),
                        }
                    }
                    _ => {}
                }
            }
            let secret = secret.ok_or_else(invalid)?;
            totp.key = Zeroizing::new(base32_decode(&secret).ok_or_else(invalid)?);
        } else {
            totp.key = Zeroizing::new(base32_decode(input).ok_or_else(invalid)?);
        }
        if totp.key.len() < 10 || !(6..=8).contains(&totp.digits) || !(10..=120).contains(&totp.period) {
            return Err(invalid());
        }
        Ok(totp)
    }

    /// The code for a Unix time, and the seconds it stays valid.
    pub fn code_at(&self, unix: u64) -> (String, u64) {
        let counter = unix / self.period;
        let alg = match self.algorithm {
            Algorithm::Sha1 => hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY,
            Algorithm::Sha256 => hmac::HMAC_SHA256,
            Algorithm::Sha512 => hmac::HMAC_SHA512,
        };
        let key = hmac::Key::new(alg, &self.key);
        let tag = hmac::sign(&key, &counter.to_be_bytes());
        let mac = tag.as_ref();
        let offset = (mac[mac.len() - 1] & 0x0f) as usize;
        let bin = (u32::from(mac[offset]) & 0x7f) << 24
            | u32::from(mac[offset + 1]) << 16
            | u32::from(mac[offset + 2]) << 8
            | u32::from(mac[offset + 3]);
        let code = bin % 10u32.pow(self.digits);
        let remaining = self.period - unix % self.period;
        (format!("{code:0width$}", width = self.digits as usize), remaining)
    }

    pub fn now(&self) -> (String, u64) {
        let unix = time::OffsetDateTime::now_utc().unix_timestamp().max(0) as u64;
        self.code_at(unix)
    }
}

fn percent_decode(s: &str) -> String {
    url::form_urlencoded::parse(format!("x={}", s.replace('+', "%2B")).as_bytes())
        .next()
        .map(|(_, v)| v.into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    // RFC 6238 appendix B: the seeds are ASCII "1234567890" repeated to the hash length.
    fn rfc(alg: Algorithm, seed: &[u8]) -> Totp {
        Totp {
            key: Zeroizing::new(seed.to_vec()),
            algorithm: alg,
            digits: 8,
            period: 30,
            issuer: None,
            account: None,
        }
    }

    #[test]
    fn matches_rfc_6238_vectors() {
        let sha1 = rfc(Algorithm::Sha1, b"12345678901234567890");
        let sha256 = rfc(Algorithm::Sha256, b"12345678901234567890123456789012");
        let sha512 = rfc(
            Algorithm::Sha512,
            b"1234567890123456789012345678901234567890123456789012345678901234",
        );
        for (t, a, b, c) in [
            (59, "94287082", "46119246", "90693936"),
            (1111111109, "07081804", "68084774", "25091201"),
            (1234567890, "89005924", "91819424", "93441116"),
            (20000000000, "65353130", "77737706", "47863826"),
        ] {
            assert_eq!(sha1.code_at(t).0, a);
            assert_eq!(sha256.code_at(t).0, b);
            assert_eq!(sha512.code_at(t).0, c);
        }
        assert_eq!(sha1.code_at(59).1, 1);
    }

    #[test]
    fn parses_keys_and_uris() {
        // "12345678901234567890" in Base32.
        let b32 = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";
        let k = Totp::parse(&b32.to_lowercase().replace("gezd", "gezd ")).unwrap();
        assert_eq!(k.code_at(59).0, "287082");
        let u = Totp::parse(&format!(
            "otpauth://totp/Example%20Co:ada@example.test?secret={b32}&issuer=Example%20Co&digits=8&period=30&algorithm=SHA1"
        ))
        .unwrap();
        assert_eq!(u.code_at(59).0, "94287082");
        assert_eq!(u.issuer.as_deref(), Some("Example Co"));
        assert_eq!(u.account.as_deref(), Some("ada@example.test"));
        for bad in [
            "",
            "not base32!",
            "GEZDGNBV",
            "otpauth://hotp/x?secret=GEZDGNBVGY3TQOJQGEZD",
            "otpauth://totp/x?digits=6",
        ] {
            assert!(Totp::parse(bad).is_err(), "{bad}");
        }
        assert!(!format!("{u:?}").contains("key"));
    }
}

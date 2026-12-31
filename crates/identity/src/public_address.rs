// cspell:ignore abcdefghijkmnpqrstuvwxyz
//! What a person puts on the web for people without an account, such as an app (ADR-0202) or a page (ADR-0270): its address,
//! which nobody guesses, and the password it may ask for.

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use bragnan_core::error::{Error, ErrorKind};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::password;

/// The shortest password: it is told to people, and tried a few times at most.
pub const MIN_PASSWORD: usize = 6;
const MAX_PASSWORD: usize = 128;
/// The longest end of an address.
pub const MAX_SLUG: usize = 64;
/// Letters and figures that nobody takes for another, at the end of an address: 50 bits.
const LETTERS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";

/// What a visitor gives with the address.
#[derive(Debug, Clone, Default)]
pub struct Key {
    pub password: Option<String>,
    /// What an opening with the password gave: it opens again without it.
    pub pass: Option<String>,
}

/// The name as an address says it, and what nobody guesses.
pub fn slug(name: &str) -> Result<String, Error> {
    let mut random = [0u8; 10];
    getrandom::fill(&mut random).map_err(|_| Error::new(ErrorKind::Internal, "random generation failed"))?;
    let end: String = random
        .iter()
        .map(|b| char::from(LETTERS[usize::from(b % 32)]))
        .collect();
    let mut out = String::new();
    for word in name
        .to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
    {
        if out.len() + word.len() > 40 {
            break;
        }
        out.push_str(word);
        out.push('-');
    }
    Ok(out + &end)
}

/// The password as it is kept: none, a new one, or the one there was.
pub async fn locked(
    wanted: bool,
    new: Option<String>,
    before: Option<String>,
) -> Result<Option<String>, Error> {
    match (wanted, new) {
        (false, _) => Ok(None),
        (true, Some(new)) => {
            match new.chars().count() {
                n if n < MIN_PASSWORD => return Err(Error::field("password", "too_short")),
                n if n > MAX_PASSWORD => return Err(Error::field("password", "too_long")),
                _ => {}
            }
            Ok(Some(password::hash(new).await?))
        }
        (true, None) => before
            .map(Some)
            .ok_or_else(|| Error::field("password", "required")),
    }
}

/// Whether a visitor may see it: `None`, it asks for its password first. Otherwise what opens it again without the password,
/// when it has one.
pub async fn opens(
    id: Uuid,
    hash: Option<&str>,
    key: Key,
    what: &'static str,
) -> Result<Option<Option<String>>, Error> {
    let Some(hash) = hash else {
        return Ok(Some(None));
    };
    let mine = pass(what, id, hash);
    match (key.pass, key.password) {
        (Some(given), _) if same(&given, &mine) => {}
        (_, Some(password)) => {
            if password.len() > 4 * MAX_PASSWORD || !password::verify(password, Some(hash.to_owned())).await {
                return Err(Error::field("password", "incorrect"));
            }
        }
        _ => return Ok(None),
    }
    Ok(Some(Some(mine)))
}

/// Shows that the password was given once. It is made with the hash, which never leaves the server: another password
/// makes another one.
fn pass(what: &str, id: Uuid, hash: &str) -> String {
    let mut h = Sha256::new();
    h.update(what.as_bytes());
    h.update(b"\0");
    h.update(id.as_bytes());
    h.update(hash.as_bytes());
    B64.encode(h.finalize())
}

fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn an_address_says_the_name_and_is_not_guessed() {
        let one = slug("Cost of a Trip!").unwrap();
        assert!(one.starts_with("cost-of-a-trip-") && one.len() == 25, "{one}");
        assert_ne!(one, slug("Cost of a Trip!").unwrap());
        for name in ["", "旅行の費用", &"word ".repeat(40), &"x".repeat(200)] {
            let slug = slug(name).unwrap();
            assert!((10..=MAX_SLUG).contains(&slug.len()), "{slug}");
            assert!(
                slug.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            );
        }
    }

    #[test]
    fn another_password_is_another_pass() {
        let id = Uuid::now_v7();
        assert_eq!(pass("x", id, "a"), pass("x", id, "a"));
        assert_ne!(pass("x", id, "a"), pass("x", id, "b"));
        assert_ne!(pass("x", id, "a"), pass("y", id, "a"));
        assert_ne!(pass("x", id, "a"), pass("x", Uuid::now_v7(), "a"));
        assert!(same("ab", "ab") && !same("ab", "ac") && !same("ab", "abc"));
    }

    #[tokio::test]
    async fn a_password_is_asked_for_once() {
        let id = Uuid::now_v7();
        assert_eq!(
            opens(id, None, Key::default(), "x").await.unwrap(),
            Some(None),
            "it has none"
        );
        assert!(locked(true, Some("short".into()), None).await.is_err());
        assert!(locked(true, None, None).await.is_err());
        assert_eq!(locked(false, Some("a secret".into()), None).await.unwrap(), None);
        let hash = locked(true, Some("a secret".into()), None).await.unwrap();
        assert_eq!(locked(true, None, hash.clone()).await.unwrap(), hash, "it stays");
        let ask = |password: Option<&str>, pass: Option<String>| Key {
            password: password.map(str::to_owned),
            pass,
        };
        assert_eq!(
            opens(id, hash.as_deref(), ask(None, None), "x").await.unwrap(),
            None
        );
        assert!(
            opens(id, hash.as_deref(), ask(Some("another"), None), "x")
                .await
                .is_err()
        );
        let pass = opens(id, hash.as_deref(), ask(Some("a secret"), None), "x")
            .await
            .unwrap()
            .unwrap();
        assert!(pass.is_some());
        let again = opens(id, hash.as_deref(), ask(None, pass.clone()), "x")
            .await
            .unwrap();
        assert_eq!(again, Some(pass));
    }
}

//! Other machines where the sandbox runs (ADR-0209), each known by a code that machine made: its name, its
//! address, the token it takes and the certificate it shows. Whoever has the code can start programs there, so
//! it is a secret, whole.

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD_NO_PAD, URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::redact::Secret;

/// How a code starts.
pub const PREFIX: &str = "bgm_";
/// Machines an instance may have.
pub const MOST: usize = 8;
pub const LONGEST_NAME: usize = 40;
/// Far more than a certificate and an address.
const LONGEST_CODE: usize = 8192;

/// A machine that runs programs and browsers for this instance.
#[derive(Debug, Clone)]
pub struct Machine {
    /// What an administrator calls it; two never have the same.
    pub name: String,
    /// `https://host:port`.
    pub url: String,
    pub token: Secret<String>,
    /// The only certificate that is believed at this address (DER).
    pub certificate: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
struct Written {
    n: String,
    u: String,
    t: String,
    c: String,
}

/// A name somebody can tell machines apart with, on one line.
pub fn valid_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name.trim() == name
        && name.chars().count() <= LONGEST_NAME
        && !name.chars().any(char::is_control)
}

fn base(url: &str) -> Option<String> {
    let url = url.trim().trim_end_matches('/');
    let rest = url.strip_prefix("https://")?;
    let bad = |c: char| c.is_whitespace() || c.is_control() || matches!(c, '/' | '?' | '#' | '@');
    (!rest.is_empty() && !rest.contains(bad)).then(|| url.to_owned())
}

impl Machine {
    pub fn new(name: &str, url: &str, token: Secret<String>, certificate: Vec<u8>) -> Option<Self> {
        let fits = valid_name(name) && token.expose().len() >= 32 && !certificate.is_empty();
        Some(Self {
            name: name.to_owned(),
            url: base(url).filter(|_| fits)?,
            token,
            certificate,
        })
    }

    /// The code an administrator pastes. As secret as the token in it.
    pub fn code(&self) -> Secret<String> {
        let written = serde_json::json!({
            "n": self.name,
            "u": self.url,
            "t": self.token.expose(),
            "c": STANDARD_NO_PAD.encode(&self.certificate),
        });
        Secret::new(format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(written.to_string())))
    }

    pub fn read(code: &str) -> Option<Self> {
        let code = code.trim();
        if code.len() > LONGEST_CODE {
            return None;
        }
        let bytes = URL_SAFE_NO_PAD.decode(code.strip_prefix(PREFIX)?).ok()?;
        let w: Written = serde_json::from_slice(&bytes).ok()?;
        Self::new(&w.n, &w.u, Secret::new(w.t), STANDARD_NO_PAD.decode(w.c).ok()?)
    }

    /// The address without its scheme, for people.
    pub fn place(&self) -> &str {
        self.url.trim_start_matches("https://")
    }

    /// Eight hexadecimal digits that stand for this machine in what is kept about it. Its certificate changes with
    /// the machine, its name does not matter.
    pub fn mark(&self) -> String {
        Sha256::digest(&self.certificate)
            .iter()
            .take(4)
            .fold(String::with_capacity(8), |mut s, b| {
                use std::fmt::Write as _;
                let _ = write!(s, "{b:02x}");
                s
            })
    }
}

/// The machines written in a setting, one code after the other. `None`: one cannot be read, two have the same name
/// or are the same, or there are too many.
pub fn all(setting: &str) -> Option<Vec<Machine>> {
    let all: Vec<Machine> = setting
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .map(Machine::read)
        .collect::<Option<_>>()?;
    let twice = all.iter().enumerate().any(|(i, m)| {
        all[..i]
            .iter()
            .any(|o| o.name.to_lowercase() == m.name.to_lowercase() || o.url == m.url || o.mark() == m.mark())
    });
    (all.len() <= MOST && !twice).then_some(all)
}

/// How [`all`] reads them again.
pub fn written(machines: &[Machine]) -> Secret<String> {
    let codes: Vec<String> = machines.iter().map(|m| m.code().expose().clone()).collect();
    // On one line, like any other secret that is typed.
    Secret::new(codes.join(" "))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn machine(name: &str, url: &str, certificate: &[u8]) -> Option<Machine> {
        Machine::new(name, url, Secret::new("t".repeat(43)), certificate.to_vec())
    }

    #[test]
    fn a_code_is_read_as_it_was_made_and_says_nothing_of_itself() {
        let m = machine("Workshop, 2nd floor", "https://203.0.113.7:8443/", b"certificate").unwrap();
        let code = m.code();
        assert!(code.expose().starts_with(PREFIX));
        let again = Machine::read(&format!("  {}\n", code.expose())).unwrap();
        assert_eq!(again.name, "Workshop, 2nd floor");
        assert_eq!(again.url, "https://203.0.113.7:8443");
        assert_eq!(again.place(), "203.0.113.7:8443");
        assert_eq!(again.token.expose(), m.token.expose());
        assert_eq!(again.mark(), m.mark());
        assert_eq!(m.mark().len(), 8);
        assert!(!format!("{m:?}{code:?}").contains("tttt"));
    }

    #[test]
    fn what_is_not_a_machine_is_refused() {
        for url in [
            "http://203.0.113.7:8443",
            "https://",
            "https://a/b",
            "https://me@host",
            "https://a b",
            "ftp://host",
        ] {
            assert!(machine("m", url, b"c").is_none(), "{url}");
        }
        assert!(machine("", "https://a", b"c").is_none());
        assert!(machine(" a", "https://a", b"c").is_none());
        assert!(machine(&"a".repeat(41), "https://a", b"c").is_none());
        assert!(machine("a", "https://a", b"").is_none());
        assert!(Machine::new("a", "https://a", Secret::new("short".into()), vec![1]).is_none());
        for code in ["", "bgm_", "bgm_e30", "something else", "bgm_@@"] {
            assert!(Machine::read(code).is_none(), "{code}");
        }
    }

    #[test]
    fn a_setting_holds_several_and_never_the_same_one_twice() {
        let (a, b) = (
            machine("One", "https://a:1", b"a").unwrap(),
            machine("Two", "https://b:1", b"b").unwrap(),
        );
        let both = written(&[a.clone(), b.clone()]);
        let read = all(both.expose()).unwrap();
        assert_eq!(
            read.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(),
            ["One", "Two"]
        );
        assert!(all("").unwrap().is_empty());
        for twin in [
            machine("ONE", "https://c:1", b"c").unwrap(),
            machine("Three", "https://a:1", b"c").unwrap(),
            machine("Three", "https://c:1", b"a").unwrap(),
        ] {
            assert!(all(written(&[a.clone(), twin]).expose()).is_none());
        }
        let many: Vec<_> = (0..=MOST)
            .map(|i| {
                machine(
                    &format!("m{i}"),
                    &format!("https://m{i}"),
                    &[u8::try_from(i).unwrap()],
                )
                .unwrap()
            })
            .collect();
        assert!(all(written(&many).expose()).is_none());
        assert!(all(&format!("{}\nnot a code", b.code().expose())).is_none());
    }
}

// cspell:ignore otpauth GEZDGNBVGY
//! Who may open a terminal of the machine (ADR-0263): a code of six digits from an authenticator app, checked here and
//! nowhere else. Its key is made by a command typed on the server itself, is kept beside the manager's token, and is
//! never given to Bragnan: whoever would hold Bragnan's own server could ask for a terminal, and not get one.

use std::path::PathBuf;

use aws_lc_rs::{hmac, rand};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use zeroize::Zeroizing;

use crate::install::Install;

/// A code is accepted one step either side of now, as everywhere.
const STEP: i64 = 30;
/// Wrong codes in a row before a wait.
const TRIES: u32 = 5;
const WAIT: i64 = 15 * 60;
const B32: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

#[derive(Serialize, Deserialize)]
struct Kept {
    /// Base32, as an authenticator app takes it.
    key: Zeroizing<String>,
    /// The step of the last accepted code: none works twice.
    #[serde(default)]
    last: i64,
    #[serde(default)]
    wrong: u32,
    /// Unix seconds until which every code is refused.
    #[serde(default)]
    wait_until: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// Nobody allowed terminals on the server itself.
    Off,
    Wrong,
    /// Too many wrong codes: how many seconds are left.
    Wait(i64),
    /// Its file cannot be read or written.
    Failed,
}

pub struct Proof {
    file: PathBuf,
    /// Two codes are never checked at once: each could be the same one.
    one: tokio::sync::Mutex<()>,
}

fn base32(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(5) * 8);
    let (mut buffer, mut bits) = (0_u32, 0_u32);
    for b in bytes {
        buffer = (buffer << 8) | u32::from(*b);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(char::from(B32[(buffer >> bits) as usize & 31]));
        }
    }
    if bits > 0 {
        out.push(char::from(B32[(buffer << (5 - bits)) as usize & 31]));
    }
    out
}

fn from_base32(text: &str) -> Option<Zeroizing<Vec<u8>>> {
    let mut out = Zeroizing::new(Vec::with_capacity(text.len() * 5 / 8));
    let (mut buffer, mut bits) = (0_u32, 0_u32);
    for c in text.bytes() {
        let v = B32.iter().position(|b| *b == c)?;
        buffer = (buffer << 5) | u32::try_from(v).ok()?;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push(u8::try_from(buffer >> bits & 255).ok()?);
        }
    }
    Some(out)
}

/// RFC 6238 with the settings every app has: SHA-1, six digits, thirty seconds.
fn code_at(key: &[u8], step: i64) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, key);
    let tag = hmac::sign(&key, &step.to_be_bytes());
    let mac = tag.as_ref();
    let at = usize::from(mac[mac.len() - 1] & 15);
    let n = u32::from_be_bytes([mac[at] & 127, mac[at + 1], mac[at + 2], mac[at + 3]]);
    format!("{:06}", n % 1_000_000)
}

impl Proof {
    pub fn of(install: &Install) -> Self {
        Self {
            file: install.state_dir().join("terminal.json"),
            one: tokio::sync::Mutex::new(()),
        }
    }

    /// Whether terminals were allowed on the server itself.
    pub fn allowed(&self) -> bool {
        self.file.is_file()
    }

    fn read(&self) -> Result<Kept, Refused> {
        let bytes = match std::fs::read(&self.file) {
            Ok(b) => Zeroizing::new(b),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(Refused::Off),
            Err(_) => return Err(Refused::Failed),
        };
        serde_json::from_slice(&bytes).map_err(|_| Refused::Failed)
    }

    fn write(&self, kept: &Kept) -> std::io::Result<()> {
        use std::io::Write as _;
        use std::os::unix::fs::OpenOptionsExt as _;
        let partial = self.file.with_extension("partial");
        let _ = std::fs::remove_file(&partial);
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&partial)?;
        file.write_all(&Zeroizing::new(serde_json::to_vec(kept)?))?;
        file.sync_all()?;
        std::fs::rename(&partial, &self.file)
    }

    /// Makes a key, in place of the one there was. The answer is what an authenticator app reads.
    pub fn allow(&self, name: &str) -> Result<Zeroizing<String>, String> {
        let mut key = Zeroizing::new([0_u8; 20]);
        rand::fill(key.as_mut()).map_err(|_| "this machine gives no random numbers")?;
        let key = Zeroizing::new(base32(key.as_ref()));
        // In an address, only what needs no escape.
        let name: String = name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || ".-_".contains(c) {
                    c
                } else {
                    '-'
                }
            })
            .take(60)
            .collect();
        let link = Zeroizing::new(format!(
            "otpauth://totp/Bragnan%20terminal:{name}?secret={}&issuer=Bragnan%20terminal",
            key.as_str()
        ));
        self.write(&Kept {
            key,
            last: 0,
            wrong: 0,
            wait_until: 0,
        })
        .map_err(|e| format!("{}: {e}", self.file.display()))?;
        Ok(link)
    }

    /// Forgets the key: no terminal opens any more.
    pub fn forbid(&self) -> Result<(), String> {
        match std::fs::remove_file(&self.file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(format!("{}: {e}", self.file.display()))
            }
            _ => Ok(()),
        }
    }

    /// Which key it is, without saying it: another one after `terminal on` was run again.
    pub fn which(&self) -> Option<[u8; 32]> {
        use sha2::Digest as _;
        let kept = self.read().ok()?;
        Some(sha2::Sha256::digest(kept.key.as_bytes()).into())
    }

    /// How many seconds every code is still refused.
    pub fn wait(&self) -> i64 {
        let now = OffsetDateTime::now_utc().unix_timestamp();
        self.read().map_or(0, |k| (k.wait_until - now).max(0))
    }

    /// Whether `code` is the one the app shows now. What is refused is written down before it is said, so that starting the
    /// manager again gives no other tries.
    pub async fn check(&self, code: &str) -> Result<(), Refused> {
        self.check_at(code, OffsetDateTime::now_utc().unix_timestamp())
            .await
    }

    async fn check_at(&self, code: &str, now: i64) -> Result<(), Refused> {
        let _one = self.one.lock().await;
        let mut kept = self.read()?;
        if kept.wait_until > now {
            return Err(Refused::Wait(kept.wait_until - now));
        }
        let key = from_base32(&kept.key).ok_or(Refused::Failed)?;
        let typed: String = code.chars().filter(|c| !c.is_whitespace()).collect();
        let step = now.div_euclid(STEP);
        let found = (step - 1..=step + 1)
            .filter(|s| *s > kept.last)
            .find(|s| bragnan_core::token::ct_eq(code_at(&key, *s).as_bytes(), typed.as_bytes()));
        let said = if let Some(s) = found {
            kept.last = s;
            kept.wrong = 0;
            Ok(())
        } else {
            kept.wrong += 1;
            if kept.wrong >= TRIES {
                kept.wrong = 0;
                kept.wait_until = now + WAIT;
                Err(Refused::Wait(WAIT))
            } else {
                Err(Refused::Wrong)
            }
        };
        // Nothing opens on a code that could be used again.
        self.write(&kept).map_err(|_| Refused::Failed)?;
        said
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    struct Folder(PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }

    fn proof(name: &str) -> (Folder, Proof) {
        let dir = std::env::temp_dir().join(format!("bragnan-proof-{name}-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(dir.join("manager")).unwrap();
        let p = Proof::of(&Install { dir: dir.clone() });
        (Folder(dir), p)
    }

    #[test]
    fn codes_are_those_of_the_standard() {
        // RFC 6238, appendix B, for SHA-1: the last six digits.
        let key = b"12345678901234567890";
        assert_eq!(code_at(key, 59 / 30), "287082");
        assert_eq!(code_at(key, 1_111_111_109 / 30), "081804");
        assert_eq!(code_at(key, 20_000_000_000 / 30), "353130");
        let text = base32(key);
        assert_eq!(text, "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");
        assert_eq!(from_base32(&text).unwrap().as_slice(), key);
        assert!(from_base32("GEZD1").is_none());
    }

    #[tokio::test]
    async fn a_code_opens_once_and_too_many_wrong_ones_are_a_wait() {
        let (folder, p) = proof("codes");
        let now = 1_800_000_000;
        assert_eq!(p.check_at("123456", now).await, Err(Refused::Off));
        let link = p.allow("my server").unwrap();
        assert!(link.contains("terminal:my-server?secret="), "{}", link.as_str());
        let kept = p.read().unwrap();
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(folder.0.join("manager/terminal.json"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let key = from_base32(&kept.key).unwrap();
        let good = |at: i64| code_at(&key, at / STEP);
        let spaced = format!("{} {}", &good(now)[..3], &good(now)[3..]);
        assert_eq!(p.check_at(&spaced, now).await, Ok(()));
        assert_eq!(p.check_at(&good(now), now).await, Err(Refused::Wrong), "used");
        assert_eq!(
            p.check_at(&good(now - STEP), now).await,
            Err(Refused::Wrong),
            "older"
        );
        for _ in 0..2 {
            assert_eq!(p.check_at("", now).await, Err(Refused::Wrong));
        }
        assert_eq!(p.check_at("000000x", now).await, Err(Refused::Wait(WAIT)));
        // A right one changes nothing until the wait is over.
        assert_eq!(
            p.check_at(&good(now + 60), now + 60).await,
            Err(Refused::Wait(WAIT - 60))
        );
        assert_eq!(p.check_at(&good(now + WAIT), now + WAIT).await, Ok(()));

        p.forbid().unwrap();
        p.forbid().unwrap();
        assert!(!p.allowed());
    }
}

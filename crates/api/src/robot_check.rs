//! The check against robots of the sign-in (ADR-0278): a calculation of the browser, made and checked here without asking
//! anyone, or the one of an outside service. A service that does not answer, or refuses its own key, never
//! locks anybody out: the calculation takes its place until it is back, and Health says so.

use std::{
    collections::HashMap,
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

use aws_lc_rs::{hmac, rand};
use bragnan_core::config::{RobotCheck, RobotService};
use bragnan_core::error::Error;
use bragnan_net::Policy;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use time::OffsetDateTime;

const TIMEOUT: Duration = Duration::from_secs(8);
/// How long a calculation may be sent back.
const FRESH_SECS: i64 = 600;
/// How long a service that failed is replaced.
const AWAY: Duration = Duration::from_secs(300);
/// Leading zero bits: about a quarter of a million tries, under a second or two on a phone.
const BITS: u32 = 18;
const MOST_USED: usize = 50_000;
const MOST_ANSWER: usize = 64 * 1024;
/// The longest answer of a service that is passed on.
const LONGEST: usize = 16 * 1024;

/// Why the service of the check could not say anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = RobotCheckTrouble)]
pub enum Trouble {
    /// No answer, or not one that can be read.
    Silent,
    /// It does not know the secret key.
    Key,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Passed,
    Refused,
    Trouble(Trouble),
}

pub struct RobotChecks {
    key: hmac::Key,
    /// Calculations already sent back, until they are too old anyway.
    used: Mutex<HashMap<String, i64>>,
    away: Mutex<Option<(Instant, Trouble)>>,
}

impl Default for RobotChecks {
    fn default() -> Self {
        let mut secret = [0u8; 32];
        // Without randomness nothing on this server works: a key nobody knows is all that is needed here.
        if rand::fill(&mut secret).is_err() {
            secret = Sha256::digest(uuid::Uuid::new_v4().as_bytes()).into();
        }
        Self {
            key: hmac::Key::new(hmac::HMAC_SHA256, &secret),
            used: Mutex::default(),
            away: Mutex::default(),
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    (s.len().is_multiple_of(2) && s.is_ascii())
        .then(|| {
            (0..s.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
                .collect()
        })
        .flatten()
}

fn zeros(hash: &[u8]) -> u32 {
    let mut n = 0;
    for b in hash {
        n += b.leading_zeros();
        if *b != 0 {
            break;
        }
    }
    n
}

impl RobotChecks {
    /// What the browser has to work on: `expires.bits.random.signature`. It sends it back followed by `.` and a number
    /// such that the SHA-256 of the whole begins with that many zero bits.
    pub fn puzzle(&self) -> String {
        self.puzzle_at(OffsetDateTime::now_utc().unix_timestamp(), BITS)
    }

    fn puzzle_at(&self, now: i64, bits: u32) -> String {
        let random = uuid::Uuid::new_v4().simple();
        let said = format!("{}.{bits}.{random}", now + FRESH_SECS);
        let signature = hex(&hmac::sign(&self.key, said.as_bytes()).as_ref()[..16]);
        format!("{said}.{signature}")
    }

    /// Whether this is a calculation asked here, done, not too old, and sent for the first time.
    pub fn solved(&self, answer: &str) -> bool {
        self.solved_at(answer, OffsetDateTime::now_utc().unix_timestamp())
    }

    fn solved_at(&self, answer: &str, now: i64) -> bool {
        if answer.len() > 200 {
            return false;
        }
        let Some((puzzle, _)) = answer.rsplit_once('.') else {
            return false;
        };
        let Some((said, signature)) = puzzle.rsplit_once('.') else {
            return false;
        };
        let expected = hmac::sign(&self.key, said.as_bytes());
        let same = unhex(signature).is_some_and(|s| {
            aws_lc_rs::constant_time::verify_slices_are_equal(&s, &expected.as_ref()[..16]).is_ok()
        });
        let mut parts = said.split('.');
        let (Some(until), Some(bits)) = (
            parts.next().and_then(|p| p.parse::<i64>().ok()),
            parts.next().and_then(|p| p.parse::<u32>().ok()),
        ) else {
            return false;
        };
        if !same || until < now || zeros(&Sha256::digest(answer.as_bytes())) < bits {
            return false;
        }
        let mut used = self.used.lock().unwrap_or_else(PoisonError::into_inner);
        if used.len() >= MOST_USED {
            used.retain(|_, until| *until >= now);
        }
        used.len() < MOST_USED && used.insert(said.to_owned(), until).is_none()
    }

    /// What replaces the service now, when it failed a moment ago.
    pub fn trouble(&self) -> Option<Trouble> {
        let away = self.away.lock().unwrap_or_else(PoisonError::into_inner);
        away.filter(|(at, _)| at.elapsed() < AWAY).map(|(_, why)| why)
    }

    fn set_trouble(&self, why: Option<Trouble>) {
        *self.away.lock().unwrap_or_else(PoisonError::into_inner) = why.map(|w| (Instant::now(), w));
    }

    /// The service the browser uses now: the calculation when nothing else is set, or while the service is away.
    pub fn in_use(&self, check: &RobotCheck) -> RobotService {
        if self.trouble().is_some() {
            RobotService::Own
        } else {
            check.service
        }
    }

    /// Whether `answer` passes the check that is set. `Trouble` was noted: from now on the calculation is asked for.
    pub async fn passes(&self, check: &RobotCheck, answer: &str) -> Verdict {
        if self.in_use(check) == RobotService::Own {
            return if self.solved(answer) {
                Verdict::Passed
            } else {
                Verdict::Refused
            };
        }
        let verdict = ask(check, answer).await;
        if let Verdict::Trouble(why) = verdict {
            tracing::warn!(
                service = check.service.as_str(),
                ?why,
                "the check against robots failed: Bragnan's own replaces it"
            );
            self.set_trouble(Some(why));
        }
        verdict
    }

    /// An administrator tries the check before it is on: it says what the service said, and changes nothing.
    pub async fn tried(&self, check: &RobotCheck, answer: &str) -> Verdict {
        if check.service == RobotService::Own {
            return if self.solved(answer) {
                Verdict::Passed
            } else {
                Verdict::Refused
            };
        }
        let verdict = ask(check, answer).await;
        if verdict == Verdict::Passed {
            self.set_trouble(None);
        }
        verdict
    }
}

/// What the services answer: nearly the same for all of them.
#[derive(Debug, Default, Deserialize)]
struct Answered {
    #[serde(default)]
    success: bool,
    #[serde(default, rename = "error-codes")]
    codes: Vec<String>,
    #[serde(default)]
    error: Value,
}

/// What the answer means. `code` is what the server of the service said before it.
fn read(service: RobotService, code: u16, body: &[u8]) -> Verdict {
    if service == RobotService::FriendlyCaptcha && code == 401 {
        return Verdict::Trouble(Trouble::Key);
    }
    let Ok(said) = serde_json::from_slice::<Answered>(body) else {
        return Verdict::Trouble(Trouble::Silent);
    };
    let about = |wanted: &[&str]| {
        said.codes.iter().any(|c| wanted.contains(&c.as_str()))
            || said.error["error_code"]
                .as_str()
                .is_some_and(|c| wanted.contains(&c))
    };
    if said.success {
        Verdict::Passed
    } else if about(&[
        "missing-input-secret",
        "invalid-input-secret",
        "sitekey-secret-mismatch",
        "not-using-dummy-passcode",
        "auth_required",
        "auth_invalid",
        "sitekey_invalid",
    ]) {
        Verdict::Trouble(Trouble::Key)
    } else if code >= 500 || about(&["internal-error"]) {
        Verdict::Trouble(Trouble::Silent)
    } else {
        Verdict::Refused
    }
}

async fn ask(check: &RobotCheck, answer: &str) -> Verdict {
    if answer.is_empty() || answer.len() > LONGEST {
        return Verdict::Refused;
    }
    match sent(check, answer).await {
        Ok((code, body)) => read(check.service, code, &body),
        Err(e) => {
            tracing::warn!(error = %e.message, "the service of the check against robots did not answer");
            Verdict::Trouble(Trouble::Silent)
        }
    }
}

/// The address of the visitor is not sent: the services say that it is optional.
async fn sent(check: &RobotCheck, answer: &str) -> Result<(u16, Vec<u8>), Error> {
    let failed = |e: &dyn std::fmt::Display| Error::new(bragnan_core::ErrorKind::Unavailable, e.to_string());
    let url = url::Url::parse(&check.verify_url).map_err(|e| failed(&e))?;
    // Another address than that of the service is only ever set by tests, on loopback.
    let policy = if url.scheme() == "https" {
        Policy::PublicOnly
    } else {
        Policy::AllowPrivate
    };
    let client = bragnan_net::client_for(&url, policy, TIMEOUT)
        .await
        .map_err(|e| failed(&e))?;
    let secret = check
        .secret
        .as_ref()
        .map(|s| s.expose().as_str())
        .unwrap_or_default();
    let mut form = vec![("response", answer)];
    let mut request = client.post(url);
    if check.service == RobotService::FriendlyCaptcha {
        request = request.header("x-api-key", secret);
        form.push(("sitekey", &check.site_key));
    } else {
        form.push(("secret", secret));
    }
    let body = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(form)
        .finish();
    let mut res = request
        .header("content-type", "application/x-www-form-urlencoded")
        .body(body)
        .send()
        .await
        .map_err(|e| failed(&e.without_url()))?;
    let code = res.status().as_u16();
    let mut body = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|e| failed(&e.without_url()))? {
        if body.len() + chunk.len() > MOST_ANSWER {
            return Err(failed(&"too long an answer"));
        }
        body.extend_from_slice(&chunk);
    }
    Ok((code, body))
}

#[cfg(test)]
pub(crate) fn solve(puzzle: &str) -> String {
    let bits: u32 = puzzle.split('.').nth(1).and_then(|b| b.parse().ok()).unwrap_or(0);
    (0u64..)
        .map(|n| format!("{puzzle}.{n}"))
        .find(|a| zeros(&Sha256::digest(a.as_bytes())) >= bits)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_calculation_counts_once_and_while_it_is_fresh() {
        let r = RobotChecks::default();
        let puzzle = r.puzzle_at(1_000, 8);
        let answer = solve(&puzzle);
        assert!(!r.solved_at(&answer, 1_000 + FRESH_SECS + 1), "too old");
        assert!(r.solved_at(&answer, 1_100));
        assert!(!r.solved_at(&answer, 1_100), "sent again");
        // The same puzzle with another number is the same puzzle.
        let other = (0u64..)
            .map(|n| format!("{puzzle}.0{n}"))
            .find(|a| zeros(&Sha256::digest(a.as_bytes())) >= 8);
        assert!(!r.solved_at(&other.unwrap_or_default(), 1_100));
    }

    #[test]
    fn a_calculation_of_ones_own_making_is_refused() {
        let r = RobotChecks::default();
        let puzzle = r.puzzle_at(1_000, 8);
        for made in [
            puzzle.replacen(".8.", ".0.", 1) + ".1",
            solve(&RobotChecks::default().puzzle_at(1_000, 8)),
            puzzle.clone(),
            String::new(),
            "a.b.c".into(),
            "é.é.é.é.é".into(),
        ] {
            assert!(!r.solved_at(&made, 1_100), "{made}");
        }
        let undone = (0u64..)
            .map(|n| format!("{puzzle}.{n}"))
            .find(|a| zeros(&Sha256::digest(a.as_bytes())) < 8);
        assert!(!r.solved_at(&undone.unwrap_or_default(), 1_100));
    }

    #[test]
    fn a_wrong_key_is_not_a_robot() {
        use RobotService::{FriendlyCaptcha, Hcaptcha, Recaptcha, Turnstile};
        for (service, code, body, verdict) in [
            (
                Turnstile,
                200,
                r#"{"success":true,"error-codes":[]}"#,
                Verdict::Passed,
            ),
            (
                Turnstile,
                200,
                r#"{"success":false,"error-codes":["timeout-or-duplicate"]}"#,
                Verdict::Refused,
            ),
            (
                Recaptcha,
                200,
                r#"{"success":false,"error-codes":["invalid-input-secret"]}"#,
                Verdict::Trouble(Trouble::Key),
            ),
            (
                Hcaptcha,
                200,
                r#"{"success":false,"error-codes":["sitekey-secret-mismatch"]}"#,
                Verdict::Trouble(Trouble::Key),
            ),
            (
                Turnstile,
                200,
                r#"{"success":false,"error-codes":["internal-error"]}"#,
                Verdict::Trouble(Trouble::Silent),
            ),
            (Hcaptcha, 503, "busy", Verdict::Trouble(Trouble::Silent)),
            (
                FriendlyCaptcha,
                401,
                r#"{"success":false,"error":{"error_code":"auth_invalid"}}"#,
                Verdict::Trouble(Trouble::Key),
            ),
            (
                FriendlyCaptcha,
                200,
                r#"{"success":false,"error":{"error_code":"response_duplicate"}}"#,
                Verdict::Refused,
            ),
            (
                FriendlyCaptcha,
                200,
                r#"{"success":true,"data":{}}"#,
                Verdict::Passed,
            ),
        ] {
            assert_eq!(read(service, code, body.as_bytes()), verdict, "{body}");
        }
    }
}

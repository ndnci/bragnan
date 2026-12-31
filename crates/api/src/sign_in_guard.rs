//! What holds back somebody who guesses passwords (ADR-0278). Failures are counted for the address they come from and for the
//! account they are about. After too many, that address, or that account for the devices it never signed in from, waits, and
//! waits twice as long each time. A device that signed in before has a count of its own: what strangers do with an
//! address of email never keeps its owner out.
//!
//! In memory: a server that starts again forgets it. Several servers behind one proxy count apart (documented).

use std::{
    collections::HashMap,
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

use serde::Serialize;
use sha2::{Digest, Sha256};

/// Nobody waits longer than this, unless the administrators chose a longer first wait.
const LONGEST: Duration = Duration::from_secs(60 * 60);
/// How long a wait is remembered, so that the next one is longer.
const REMEMBERED: Duration = Duration::from_secs(24 * 60 * 60);
const MOST_KEPT: usize = 20_000;
/// Failures after which a sign-in shows it is not made by a robot, when the check is for these only.
const DOUBT: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rules {
    pub tries: u32,
    /// How long failures count, and the first wait.
    pub wait: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = HeldBackKind)]
pub enum Kind {
    Address,
    /// An account, for the devices that never signed in to it.
    Account,
    /// The devices that signed in to an account before.
    KnownDevice,
}

/// Whose tries are counted.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Who {
    kind: Kind,
    name: String,
}

impl Who {
    /// What a try is counted for: a device known to the account answers for itself alone.
    pub fn of(address: Option<&str>, account: &str, known: bool) -> Vec<Who> {
        let name: String = account.trim().to_lowercase().chars().take(254).collect();
        if known {
            return vec![Who {
                kind: Kind::KnownDevice,
                name,
            }];
        }
        vec![
            Who {
                kind: Kind::Address,
                name: address.unwrap_or("unknown").to_owned(),
            },
            Who {
                kind: Kind::Account,
                name,
            },
        ]
    }

    pub fn address(address: Option<&str>) -> Vec<Who> {
        vec![Who {
            kind: Kind::Address,
            name: address.unwrap_or("unknown").to_owned(),
        }]
    }

    /// Names it in an address without writing an email there.
    pub fn id(&self) -> String {
        let hash = Sha256::digest(format!("{:?}|{}", self.kind, self.name));
        hash.iter().take(12).map(|b| format!("{b:02x}")).collect()
    }
}

#[derive(Debug, Clone, Copy)]
struct Count {
    tries: u32,
    since: Instant,
    last: Instant,
    until: Option<Instant>,
    /// Waits given one after the other.
    waits: u32,
}

/// Somebody who waits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    pub id: String,
    pub kind: Kind,
    pub name: String,
    pub left: Duration,
}

fn one_less(all: &mut HashMap<Who, Count>, who: &Who) {
    if let Some(c) = all.get_mut(who) {
        c.tries = c.tries.saturating_sub(1);
    }
}

#[derive(Default)]
pub struct Guard(Mutex<HashMap<Who, Count>>);

impl Guard {
    fn all(&self) -> std::sync::MutexGuard<'_, HashMap<Who, Count>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// How long the one of these who waits the longest still has to wait.
    pub fn waits(&self, who: &[Who]) -> Option<Duration> {
        let (all, now) = (self.all(), Instant::now());
        who.iter()
            .filter_map(|w| all.get(w)?.until?.checked_duration_since(now))
            .filter(|d| !d.is_zero())
            .max()
    }

    /// Counts a try before it is made, so that a thousand sent together are a thousand; or says how long to wait.
    pub fn begin(&self, who: &[Who], rules: Rules) -> Result<(), Duration> {
        self.begin_at(who, rules, Instant::now())
    }

    fn begin_at(&self, who: &[Who], rules: Rules, now: Instant) -> Result<(), Duration> {
        let mut all = self.all();
        if all.len() > MOST_KEPT {
            all.retain(|_, c| now.duration_since(c.last) < rules.wait || c.until.is_some_and(|u| u > now));
        }
        // Nothing is counted for one while another one waits: knocking on a closed door changes nothing.
        let left = who
            .iter()
            .filter_map(|w| all.get(w)?.until?.checked_duration_since(now))
            .filter(|d| !d.is_zero())
            .max();
        if let Some(left) = left {
            return Err(left);
        }
        let mut wait = None;
        for w in who {
            let c = all.entry(w.clone()).or_insert(Count {
                tries: 0,
                since: now,
                last: now,
                until: None,
                waits: 0,
            });
            if now.duration_since(c.last) >= REMEMBERED {
                c.waits = 0;
            }
            if c.until.is_some() || now.duration_since(c.since) >= rules.wait {
                (c.tries, c.since, c.until) = (0, now, None);
            }
            c.tries += 1;
            c.last = now;
            if c.tries > rules.tries {
                let long = rules.wait.saturating_mul(1 << c.waits.min(10));
                let long = long.min(LONGEST.max(rules.wait));
                c.until = Some(now + long);
                c.waits += 1;
                wait = wait.max(Some(long));
            }
        }
        wait.map_or(Ok(()), Err)
    }

    /// The try was right. The account starts afresh; the address only gets this one back, or somebody with an account
    /// here would guess the passwords of others between two sign-ins of their own.
    pub fn passed(&self, who: &[Who]) {
        let mut all = self.all();
        for w in who {
            if w.kind == Kind::Address {
                one_less(&mut all, w);
            } else {
                all.remove(w);
            }
        }
    }

    /// The try could not be made: it does not count, and those before it still do.
    pub fn not_made(&self, who: &[Who]) {
        let mut all = self.all();
        for w in who {
            one_less(&mut all, w);
        }
    }

    /// Whether the last tries for one of these failed often enough to ask for the check against robots.
    pub fn doubts(&self, who: &[Who], rules: Rules) -> bool {
        let (all, now) = (self.all(), Instant::now());
        who.iter().filter_map(|w| all.get(w)).any(|c| {
            (c.waits > 0 && now.duration_since(c.last) < REMEMBERED)
                || (c.tries >= DOUBT && now.duration_since(c.since) < rules.wait)
        })
    }

    /// Who waits now, the longest first.
    pub fn held(&self) -> Vec<Held> {
        let now = Instant::now();
        let mut held: Vec<Held> = self
            .all()
            .iter()
            .filter_map(|(w, c)| {
                let left = c.until?.checked_duration_since(now).filter(|d| !d.is_zero())?;
                Some(Held {
                    id: w.id(),
                    kind: w.kind,
                    name: w.name.clone(),
                    left,
                })
            })
            .collect();
        held.sort_by(|a, b| b.left.cmp(&a.left).then_with(|| a.name.cmp(&b.name)));
        held
    }

    /// Lets one in at once; false when nobody of that id waits.
    pub fn let_in(&self, id: &str) -> bool {
        let mut all = self.all();
        let before = all.len();
        all.retain(|w, _| w.id() != id);
        all.len() < before
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    const RULES: Rules = Rules {
        tries: 3,
        wait: Duration::from_secs(300),
    };

    #[test]
    fn the_wait_begins_after_the_tries_and_grows() {
        let (g, t) = (Guard::default(), Instant::now());
        let who = Who::of(Some("203.0.113.7"), "ada@example.test", false);
        for _ in 0..3 {
            assert!(g.begin_at(&who, RULES, t).is_ok());
        }
        assert_eq!(g.begin_at(&who, RULES, t), Err(RULES.wait));
        let half = t + RULES.wait / 2;
        assert_eq!(g.begin_at(&who, RULES, half), Err(RULES.wait / 2));
        // Knocking meanwhile did not make it longer, and it starts afresh after it.
        let after = t + RULES.wait;
        for _ in 0..3 {
            assert!(g.begin_at(&who, RULES, after).is_ok());
        }
        assert_eq!(g.begin_at(&who, RULES, after), Err(RULES.wait * 2));
        // A day later, the first wait is the short one again.
        let later = after + REMEMBERED + RULES.wait;
        for _ in 0..3 {
            assert!(g.begin_at(&who, RULES, later).is_ok());
        }
        assert_eq!(g.begin_at(&who, RULES, later), Err(RULES.wait));
    }

    #[test]
    fn the_failures_of_strangers_never_hold_a_known_device() {
        let g = Guard::default();
        for n in 0..4 {
            let _ = g.begin(
                &Who::of(Some(&format!("198.51.100.{n}")), "ada@example.test", false),
                RULES,
            );
        }
        assert!(
            g.begin(&Who::of(Some("192.0.2.1"), "Ada@example.test ", false), RULES)
                .is_err()
        );
        let mine = Who::of(Some("192.0.2.1"), "ada@example.test", true);
        assert!(g.begin(&mine, RULES).is_ok());
        g.passed(&mine);
        assert_eq!(g.held().len(), 1);
        let held = g.held().remove(0);
        assert_eq!(
            (held.kind, held.name.as_str()),
            (Kind::Account, "ada@example.test")
        );
        assert!(g.let_in(&held.id) && !g.let_in(&held.id));
        assert!(
            g.begin(&Who::of(Some("192.0.2.9"), "ada@example.test", false), RULES)
                .is_ok()
        );
    }

    #[test]
    fn a_sign_in_of_ones_own_does_not_clear_the_address() {
        let g = Guard::default();
        let (theirs, own) = (
            |n| Who::of(Some("203.0.113.7"), &format!("victim{n}@example.test"), false),
            Who::of(Some("203.0.113.7"), "mallory@example.test", false),
        );
        let mut let_through = 0;
        for n in 0..10 {
            let_through += u32::from(g.begin(&theirs(n), RULES).is_ok());
            if g.begin(&own, RULES).is_ok() {
                g.passed(&own);
            }
        }
        assert_eq!(let_through, RULES.tries);
    }

    #[test]
    fn a_try_that_was_not_made_clears_nothing() {
        let g = Guard::default();
        let who = Who::of(Some("203.0.113.7"), "ada@example.test", false);
        for _ in 0..2 {
            g.begin(&who, RULES).unwrap();
        }
        for _ in 0..5 {
            g.begin(&who, RULES).unwrap();
            g.not_made(&who);
        }
        g.begin(&who, RULES).unwrap();
        assert!(g.begin(&who, RULES).is_err());
    }

    #[test]
    fn a_few_failures_are_enough_to_doubt() {
        let g = Guard::default();
        let who = Who::of(Some("203.0.113.7"), "ada@example.test", false);
        g.begin(&who, RULES).unwrap();
        assert!(!g.doubts(&who, RULES));
        g.begin(&who, RULES).unwrap();
        assert!(g.doubts(&who, RULES));
        assert!(g.doubts(&Who::address(Some("203.0.113.7")), RULES));
        assert!(!g.doubts(&Who::address(Some("203.0.113.8")), RULES));
    }
}

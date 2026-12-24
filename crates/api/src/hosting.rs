//! The subscription of a hosted instance (ADR-0148), read at the service that hosts it with a key that
//! only reads. What comes back are data of `contracts/cloud/v1/subscription.schema.json`: Bragnan draws
//! them itself, and follows no link that leaves the service.

use std::time::{Duration, Instant};

use bragnan_core::config::CloudSubscriptionConfig;
use bragnan_net::{Policy, Url};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use tokio::sync::Mutex;
use utoipa::ToSchema;

/// The same answer serves whoever looks for that long: opening the screen twice asks once.
const FRESH: Duration = Duration::from_secs(20);
const TIMEOUT: Duration = Duration::from_secs(10);
/// A subscription is about one kilobyte.
const MOST_BYTES: usize = 64 * 1024;
const MOST_UPGRADES: usize = 5;
const LONGEST_NAME: usize = 60;
const LONGEST_LINK: usize = 500;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = HostedMoney)]
pub struct Money {
    pub cents: i64,
    /// ISO 4217.
    pub currency: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = HostedInterval)]
pub enum Interval {
    Month,
    Year,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = HostedPrice)]
pub struct Price {
    pub cents: i64,
    pub currency: String,
    pub interval: Interval,
}

/// What a plan gives; `null` when it has no such limit.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = HostedLimits)]
pub struct Limits {
    /// People on the instance, its owner included.
    #[serde(default)]
    pub people: Option<u32>,
    #[serde(default)]
    pub disk_gb: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = HostedStatus)]
pub enum Status {
    Active,
    /// The last payment did not go through.
    PaymentFailed,
    /// Cancelled, and used until `ends_at`.
    Ending,
}

/// A larger plan. Its page, at the hosting service, asks to confirm: opening it changes nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = HostedUpgrade)]
pub struct Upgrade {
    pub plan: String,
    pub price: Price,
    #[serde(default)]
    #[schema(required = true)]
    pub limits: Limits,
    pub url: String,
}

/// Pages of the hosting service.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = HostedLinks)]
pub struct Links {
    #[serde(default)]
    pub credit: Option<String>,
    /// The invoices and the card.
    #[serde(default)]
    pub payments: Option<String>,
}

/// The subscription as the hosting service tells it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = HostedSubscription)]
pub struct Subscription {
    pub plan: String,
    pub price: Price,
    pub status: Status,
    /// The next payment.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub renews_at: Option<OffsetDateTime>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub ends_at: Option<OffsetDateTime>,
    /// The plan the instance is being moved to at this moment.
    #[serde(default)]
    pub changing_to: Option<String>,
    #[serde(default)]
    #[schema(required = true)]
    pub limits: Limits,
    /// The instance has its server to itself.
    #[serde(default)]
    pub own_server: bool,
    /// What is left for the models supplied with the hosting.
    #[serde(default)]
    pub credit: Option<Money>,
    /// The larger plans, the nearest first; empty when a change is not possible now.
    #[serde(default)]
    #[schema(required = true)]
    pub upgrades: Vec<Upgrade>,
    #[serde(default)]
    #[schema(required = true)]
    pub links: Links,
}

/// Why the subscription could not be read, for the log: never what the service answered.
#[derive(Debug, PartialEq, Eq)]
pub enum Unread {
    Unreachable,
    /// With this status.
    Answered(u16),
    NotASubscription,
}

/// Reads the subscription and keeps it for a moment.
#[derive(Default)]
pub struct Reader(Mutex<Option<(Instant, String, Subscription)>>);

impl Reader {
    /// `account`: the page of the hosting account, whose origin is the only one links may have. A failure
    /// is not kept and nothing is tried again by itself: the next look asks once more.
    pub async fn read(&self, cfg: &CloudSubscriptionConfig, account: &str) -> Result<Subscription, Unread> {
        // Held while asking: people who look at the same moment wait for the same answer.
        let mut last = self.0.lock().await;
        if let Some((at, url, known)) = last.as_ref()
            && at.elapsed() < FRESH
            && *url == cfg.url
        {
            return Ok(known.clone());
        }
        let read = checked(ask(cfg).await?, account).ok_or(Unread::NotASubscription)?;
        *last = Some((Instant::now(), cfg.url.clone(), read.clone()));
        Ok(read)
    }
}

async fn ask(cfg: &CloudSubscriptionConfig) -> Result<Subscription, Unread> {
    let url = bragnan_net::validate_url(&cfg.url).map_err(|_| Unread::Unreachable)?;
    // Plain HTTP is only accepted by the configuration on loopback, outside production.
    let policy = if url.scheme() == "http" {
        Policy::AllowPrivate
    } else {
        Policy::PublicOnly
    };
    let client = bragnan_net::client_for(&url, policy, TIMEOUT)
        .await
        .map_err(|_| Unread::Unreachable)?;
    let mut res = client
        .get(url)
        .bearer_auth(cfg.key.expose())
        .send()
        .await
        .map_err(|_| Unread::Unreachable)?;
    if !res.status().is_success() {
        return Err(Unread::Answered(res.status().as_u16()));
    }
    let mut body = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|_| Unread::Unreachable)? {
        if body.len() + chunk.len() > MOST_BYTES {
            return Err(Unread::NotASubscription);
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).map_err(|_| Unread::NotASubscription)
}

/// What the service said, once it fits the contract; links that leave the service are dropped.
fn checked(mut s: Subscription, account: &str) -> Option<Subscription> {
    let origin = Url::parse(account).ok()?.origin();
    let ours = |link: &str| {
        link.len() <= LONGEST_LINK
            && Url::parse(link)
                .is_ok_and(|u| u.origin() == origin && u.username().is_empty() && u.password().is_none())
    };
    let named = |n: &str| {
        let len = n.trim().chars().count();
        (1..=LONGEST_NAME).contains(&len) && !n.chars().any(char::is_control)
    };
    let currency = |c: &str| c.len() == 3 && c.bytes().all(|b| b.is_ascii_uppercase());
    let priced = |p: &Price| p.cents >= 0 && currency(&p.currency);

    let good = named(&s.plan)
        && priced(&s.price)
        && s.changing_to.as_deref().is_none_or(named)
        && s.credit
            .as_ref()
            .is_none_or(|c| c.cents >= 0 && currency(&c.currency));
    if !good {
        return None;
    }
    s.upgrades
        .retain(|u| named(&u.plan) && priced(&u.price) && ours(&u.url));
    s.upgrades.truncate(MOST_UPGRADES);
    s.links.credit = s.links.credit.filter(|l| ours(l));
    s.links.payments = s.links.payments.filter(|l| ours(l));
    Some(s)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    const ACCOUNT: &str = "https://hosting.example.com/account";

    fn example() -> Subscription {
        serde_json::from_str(include_str!(
            "../../../contracts/cloud/v1/examples/valid/subscription.Subscription.solo.json"
        ))
        .unwrap()
    }

    #[test]
    fn what_the_contract_shows_is_read_whole() {
        let read = checked(example(), ACCOUNT).unwrap();
        assert_eq!(read, example());
        assert_eq!(read.upgrades.len(), 2);
        let ending: Subscription = serde_json::from_str(include_str!(
            "../../../contracts/cloud/v1/examples/valid/subscription.Subscription.ending.json"
        ))
        .unwrap();
        assert_eq!(checked(ending, ACCOUNT).unwrap().status, Status::Ending);
    }

    #[test]
    fn a_link_that_leaves_the_service_is_not_followed() {
        for bad in [
            "javascript:alert(1)",
            "https://hosting.example.com.evil.example/pay",
            "https://user@hosting.example.com/pay",
            "http://hosting.example.com/pay",
            "/pay",
        ] {
            let mut s = example();
            s.links.payments = Some(bad.to_owned());
            s.upgrades[0].url = bad.to_owned();
            let read = checked(s, ACCOUNT).unwrap();
            assert_eq!(read.links.payments, None, "{bad}");
            assert_eq!(read.upgrades.len(), 1, "{bad}");
        }
    }

    #[test]
    fn what_does_not_fit_is_refused() {
        let with = |change: fn(&mut Subscription)| {
            let mut s = example();
            change(&mut s);
            checked(s, ACCOUNT)
        };
        assert!(with(|s| s.plan = "x".repeat(61)).is_none());
        assert!(with(|s| s.plan = " ".to_owned()).is_none());
        assert!(with(|s| s.price.cents = -1).is_none());
        assert!(with(|s| s.price.currency = "eur".to_owned()).is_none());
        assert!(with(|s| s.changing_to = Some("a\nb".to_owned())).is_none());
    }
}

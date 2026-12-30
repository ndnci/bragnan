//! What is left at a service: the credit of the account, and how much of each limit is used (ADR-0252).
//!
//! Only from the addresses that a service documents for the key people already gave. Everything is optional: a service
//! that says nothing, says it in another way or refuses the key gives nothing at all, never a zero.

use bragnan_net::reqwest::header::{self, HeaderMap, HeaderName, HeaderValue};
use serde_json::Value;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::{ErrorKind, ProviderConfig, ProviderError, ProviderKind, endpoint, http};

/// The period of a limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Span {
    FiveHours,
    Day,
    Week,
    Month,
    /// What the plan includes, until it is renewed.
    Plan,
    /// A cap put on this very key, that nothing renews.
    Key,
}

impl Span {
    pub fn as_str(self) -> &'static str {
        match self {
            Span::FiveHours => "five_hours",
            Span::Day => "day",
            Span::Week => "week",
            Span::Month => "month",
            Span::Plan => "plan",
            Span::Key => "key",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Credit {
    pub amount: f64,
    /// ISO 4217.
    pub currency: &'static str,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Limit {
    pub span: Span,
    /// The used part, from 0 to 1.
    pub used: f64,
    /// What is left of it, when it is money.
    pub left: Option<Credit>,
    pub resets_at: Option<OffsetDateTime>,
}

/// What a service says is left. Both may be empty: it answered, and there is nothing to show.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Left {
    /// The credit that was paid or given, outside of what a plan includes.
    pub credit: Option<Credit>,
    pub limits: Vec<Limit>,
}

impl Left {
    /// Nothing can be asked of the service now: a limit is reached, or there is no credit and no plan.
    pub fn exhausted(&self) -> bool {
        let empty = self.credit.as_ref().is_some_and(|c| c.amount <= 0.0);
        let reached = self.limits.iter().any(|l| l.used >= 1.0);
        // Credit goes on where a plan ends.
        if self.limits.is_empty() || self.credit.as_ref().is_some_and(|c| c.amount > 0.0) {
            // A cap of the key holds whatever the account has.
            return empty || self.limits.iter().any(|l| l.span == Span::Key && l.used >= 1.0);
        }
        reached
    }
}

/// Whether the service documents a way to ask with an ordinary key.
pub fn known(kind: ProviderKind) -> bool {
    matches!(
        kind,
        ProviderKind::Vercel
            | ProviderKind::Openrouter
            | ProviderKind::Deepseek
            | ProviderKind::Moonshot
            | ProviderKind::Novita
            | ProviderKind::Elevenlabs
            | ProviderKind::Minimax
            | ProviderKind::OllamaCloud
    )
}

/// Asks the service. `None`: it has no such address, or what it said is not understood.
pub async fn ask(cfg: &ProviderConfig) -> Result<Option<Left>, ProviderError> {
    if !known(cfg.kind) {
        return Ok(None);
    }
    let Some(key) = cfg.api_key.as_ref().filter(|k| !k.trim().is_empty()) else {
        return Ok(None);
    };
    let (name, value) = match cfg.kind {
        ProviderKind::Elevenlabs => (HeaderName::from_static("xi-api-key"), key.trim().to_owned()),
        _ => (header::AUTHORIZATION, format!("Bearer {}", key.trim())),
    };
    let mut value = HeaderValue::from_str(&value)
        .map_err(|_| ProviderError::new(ErrorKind::Auth, "the API key contains invalid characters"))?;
    value.set_sensitive(true);
    let headers = HeaderMap::from_iter([(name, value)]);
    let at = endpoint(cfg)?;
    let get = async |path: &str| http::get_json(&at, path, headers.clone(), &cfg.api_key).await;
    Ok(match cfg.kind {
        ProviderKind::Vercel => vercel(&get("credits").await?),
        ProviderKind::Openrouter => {
            let mut left = openrouter_key(&get("key").await?);
            // Most keys may not read the account: only its owner's.
            if let Ok(account) = get("credits").await {
                left.credit = openrouter_credits(&account);
            }
            Some(left)
        }
        ProviderKind::Deepseek => deepseek(&get("/user/balance").await?),
        ProviderKind::Moonshot => moonshot(&get("users/me/balance").await?),
        ProviderKind::Novita => novita(&get("/openapi/v1/billing/balance/detail").await?),
        ProviderKind::Elevenlabs => elevenlabs(&get("/v1/user/subscription").await?),
        ProviderKind::Minimax => minimax(&get("/backend/account/token_plan/remains_percent").await?),
        ProviderKind::OllamaCloud => ollama(&get("/api/balance").await?),
        _ => None,
    }
    .filter(|l| l.credit.is_some() || !l.limits.is_empty()))
}

/// A number, written as one or as text, with or without `%`.
fn number(v: &Value) -> Option<f64> {
    let n = match v {
        Value::Number(n) => n.as_f64()?,
        Value::String(s) => s.trim().trim_end_matches('%').trim_end().parse().ok()?,
        _ => return None,
    };
    n.is_finite().then_some(n)
}

fn date(v: &Value) -> Option<OffsetDateTime> {
    OffsetDateTime::parse(v.as_str()?, &Rfc3339).ok()
}

fn seconds(v: &Value) -> Option<OffsetDateTime> {
    OffsetDateTime::from_unix_timestamp(v.as_i64().filter(|s| *s > 0)?).ok()
}

fn millis(v: &Value) -> Option<OffsetDateTime> {
    OffsetDateTime::from_unix_timestamp(v.as_i64().filter(|ms| *ms > 0)? / 1000).ok()
}

fn dollars(amount: f64) -> Credit {
    Credit {
        amount,
        currency: "USD",
    }
}

/// `used` of `total`, unless the total means nothing.
fn part(used: f64, total: f64) -> Option<f64> {
    (total > 0.0).then(|| (used / total).clamp(0.0, 1.0))
}

fn vercel(v: &Value) -> Option<Left> {
    let mut left = Left {
        credit: number(&v["balance"]).map(dollars),
        limits: vec![],
    };
    // A Token Pass: what the month includes, and a window of five hours inside it. Its numbers look like dollars and are
    // not: they are credits of the pass, worth five to twenty times as much depending on the model. Only the part is said.
    let pass = &v["token_pass"];
    if let (Some(granted), Some(remaining)) = (number(&pass["granted"]), number(&pass["remaining"]))
        && let Some(used) = part(granted - remaining, granted)
    {
        left.limits.push(Limit {
            span: Span::Plan,
            used,
            left: None,
            resets_at: date(&pass["resets_at"]),
        });
    }
    let window = &pass["window"];
    if let (Some(limit), Some(spent)) = (number(&window["limit"]), number(&window["used"]))
        && let Some(used) = part(spent, limit)
    {
        left.limits.push(Limit {
            span: Span::FiveHours,
            used,
            left: None,
            resets_at: date(&window["resets_at"]),
        });
    }
    Some(left)
}

fn openrouter_key(v: &Value) -> Left {
    let d = &v["data"];
    let mut left = Left::default();
    // No cap on the key: nothing to show, it is not a balance.
    if let (Some(limit), Some(remaining)) = (number(&d["limit"]), number(&d["limit_remaining"])) {
        let span = match d["limit_reset"].as_str() {
            Some("daily") => Span::Day,
            Some("weekly") => Span::Week,
            Some("monthly") => Span::Month,
            _ => Span::Key,
        };
        // A cap of nothing lets nothing through.
        left.limits.push(Limit {
            span,
            used: part(limit - remaining, limit).unwrap_or(1.0),
            left: Some(dollars(remaining.max(0.0))),
            resets_at: date(&d["effective_budget"]["resets_at"]),
        });
    }
    left
}

fn openrouter_credits(v: &Value) -> Option<Credit> {
    let bought = number(&v["data"]["total_credits"])?;
    Some(dollars(bought - number(&v["data"]["total_usage"])?))
}

fn deepseek(v: &Value) -> Option<Left> {
    let all: Vec<Credit> = v["balance_infos"]
        .as_array()?
        .iter()
        .filter_map(|b| {
            let currency = match b["currency"].as_str()? {
                "USD" => "USD",
                "CNY" => "CNY",
                _ => return None,
            };
            Some(Credit {
                amount: number(&b["total_balance"])?,
                currency,
            })
        })
        .collect();
    // An account may have both currencies: the one that has something.
    let credit = all.iter().find(|c| c.amount > 0.0).or(all.first()).cloned();
    Some(Left {
        credit,
        limits: vec![],
    })
}

fn moonshot(v: &Value) -> Option<Left> {
    Some(Left {
        credit: Some(dollars(number(&v["data"]["available_balance"])?)),
        limits: vec![],
    })
}

fn novita(v: &Value) -> Option<Left> {
    // In ten-thousandths of a dollar.
    Some(Left {
        credit: Some(dollars(number(&v["availableBalance"])? / 10_000.0)),
        limits: vec![],
    })
}

fn elevenlabs(v: &Value) -> Option<Left> {
    let used = part(number(&v["character_count"])?, number(&v["character_limit"])?)?;
    Some(Left {
        credit: None,
        limits: vec![Limit {
            span: Span::Plan,
            used,
            left: None,
            resets_at: seconds(&v["next_character_count_reset_unix"]),
        }],
    })
}

fn minimax(v: &Value) -> Option<Left> {
    let pool = v["model_remains"].as_array()?.first()?;
    let limit = |span, prefix: &str, end: &str| {
        // 1: under way, 2: used up, 3: no limit.
        let used = match pool[format!("{prefix}_status")].as_i64()? {
            2 => 1.0,
            1 => part(
                number(&pool[format!("{prefix}_used_percent")])?,
                number(&pool[format!("{prefix}_total_percent")]).unwrap_or(100.0),
            )?,
            _ => return None,
        };
        Some(Limit {
            span,
            used,
            left: None,
            resets_at: millis(&pool[end]),
        })
    };
    let limits = [
        limit(Span::FiveHours, "current_interval", "end_time"),
        limit(Span::Week, "current_weekly", "weekly_end_time"),
    ];
    Some(Left {
        credit: None,
        limits: limits.into_iter().flatten().collect(),
    })
}

fn ollama(v: &Value) -> Option<Left> {
    let included = &v["included"];
    let mut limits = Vec::new();
    if let (Some(balance), Some(allowance)) = (
        number(&included["balance_usd"]),
        number(&included["allowance_usd"]),
    ) && let Some(used) = part(allowance - balance, allowance)
    {
        limits.push(Limit {
            span: Span::Plan,
            used,
            left: Some(dollars(balance.max(0.0))),
            resets_at: date(&included["period"]["until"]),
        });
    }
    // Older plans.
    for (span, name) in [(Span::FiveHours, "session"), (Span::Week, "weekly")] {
        if let Some(left) = number(&included[name]["remaining_percent"]) {
            limits.push(Limit {
                span,
                used: (1.0 - left / 100.0).clamp(0.0, 1.0),
                left: None,
                resets_at: date(&included[name]["resets_at"]),
            });
        }
    }
    Some(Left {
        // A plan with nothing bought besides has no credit to speak of.
        credit: number(&v["purchased"]["balance_usd"])
            .filter(|b| *b > 0.0 || limits.is_empty())
            .map(dollars),
        limits,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;
    use time::macros::datetime;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    /// What the service really answered on 2026-12-29: its numbers are text.
    #[test]
    fn vercel_says_the_credit_the_plan_and_the_window() {
        let v = json!({ "balance": "0", "total_used": "1.1486672706", "token_pass": {
            "granted": "5", "remaining": "3.8513327294", "resets_at": "2027-01-27T08:00:00.000Z",
            "window": { "limit": "1", "used": "0.1990128984", "started_at": "2026-12-29T16:53:11.440Z",
                        "resets_at": "2026-12-29T21:53:11.440Z" } } });
        let left = vercel(&v).unwrap();
        assert_eq!(left.credit, Some(dollars(0.0)));
        assert_eq!(
            left.limits.iter().map(|l| l.span).collect::<Vec<_>>(),
            [Span::Plan, Span::FiveHours]
        );
        assert!(close(left.limits[0].used, 0.229_733_454_12));
        assert!(close(left.limits[1].used, 0.199_012_898_4));
        assert_eq!(left.limits[0].resets_at, Some(datetime!(2027-01-27 08:00:00 UTC)));
        assert!(!left.exhausted(), "the plan goes on without credit");
        assert!(
            left.limits.iter().all(|l| l.left.is_none()),
            "credits of the pass are not money"
        );

        // Without a plan, and no window under way.
        let left = vercel(&json!({ "balance": "12.5", "token_pass": null })).unwrap();
        assert_eq!((left.credit, left.limits.len()), (Some(dollars(12.5)), 0));
        let v = json!({ "balance": "0", "token_pass": { "granted": "5", "remaining": "0", "window": null } });
        assert!(vercel(&v).unwrap().exhausted());
    }

    #[test]
    fn openrouter_says_the_cap_of_the_key_and_the_account_when_it_may() {
        assert_eq!(
            openrouter_key(&json!({ "data": { "limit": null, "limit_remaining": null, "usage": 3.2 } })),
            Left::default()
        );
        let v = json!({ "data": { "limit": 20, "limit_remaining": 5, "limit_reset": "monthly",
                                  "effective_budget": { "resets_at": "2027-01-01T00:00:00.000Z" } } });
        let left = openrouter_key(&v);
        assert_eq!(left.limits[0].span, Span::Month);
        assert!(close(left.limits[0].used, 0.75));
        assert!(left.limits[0].resets_at.is_some());
        let v = json!({ "data": { "limit": 10, "limit_remaining": 0, "limit_reset": null } });
        let mut left = openrouter_key(&v);
        left.credit =
            openrouter_credits(&json!({ "data": { "total_credits": 100.5, "total_usage": 25.75 } }));
        assert_eq!(left.credit, Some(dollars(74.75)));
        assert!(
            left.exhausted(),
            "a cap of the key holds whatever the account has"
        );
        assert_eq!(openrouter_credits(&json!({ "error": { "code": 403 } })), None);
    }

    /// The examples of their documentation.
    #[test]
    fn the_services_that_say_an_amount() {
        let v = json!({ "is_available": true, "balance_infos": [
            { "currency": "CNY", "total_balance": "0.00", "granted_balance": "0.00", "topped_up_balance": "0.00" },
            { "currency": "USD", "total_balance": "110.00", "granted_balance": "10.00", "topped_up_balance": "100.00" }] });
        assert_eq!(deepseek(&v).unwrap().credit, Some(dollars(110.0)));
        let v = json!({ "code": 0, "status": true, "scode": "0x0",
                        "data": { "available_balance": 49.58894, "voucher_balance": 46.58893, "cash_balance": 3.00001 } });
        assert_eq!(moonshot(&v).unwrap().credit, Some(dollars(49.58894)));
        let v = json!({ "availableBalance": "1000000", "cashBalance": "800000", "creditLimit": "200000",
                        "pendingCharges": "0", "outstandingInvoices": "0" });
        assert_eq!(novita(&v).unwrap().credit, Some(dollars(100.0)));
        let owed = json!({ "data": { "available_balance": -1.5 } });
        assert!(moonshot(&owed).unwrap().exhausted());
    }

    #[test]
    fn the_services_that_say_a_part() {
        let v = json!({ "tier": "starter", "character_count": 1000, "character_limit": 10000,
                        "next_character_count_reset_unix": 1_738_356_858 });
        let left = elevenlabs(&v).unwrap();
        assert!(close(left.limits[0].used, 0.1) && left.limits[0].resets_at.is_some());

        let v = json!({ "base_resp": { "status_code": 0 }, "model_remains": [{ "model_name": "general",
            "current_interval_used_percent": "8%", "current_interval_total_percent": "100%",
            "current_interval_status": 1, "end_time": 1_796_731_215_319_i64,
            "current_weekly_used_percent": "19%", "current_weekly_total_percent": "100%",
            "current_weekly_status": 3, "weekly_end_time": 1_797_274_352_477_i64 }] });
        let left = minimax(&v).unwrap();
        assert_eq!(left.limits.len(), 1, "no limit on the week: nothing to show");
        assert!(close(left.limits[0].used, 0.08));

        let v = json!({ "included": { "balance_usd": 72.5, "allowance_usd": 100,
                          "period": { "from": "2026-09-15T09:30:00Z", "until": "2026-10-15T09:30:00Z" } },
                        "purchased": { "balance_usd": 25 } });
        let left = ollama(&v).unwrap();
        assert!(close(left.limits[0].used, 0.275));
        assert_eq!(left.credit, Some(dollars(25.0)));
        let v = json!({ "included": { "session": { "remaining_percent": 0, "resets_at": "2026-10-01T07:00:00Z" },
                                      "weekly": { "remaining_percent": 40, "resets_at": "2026-10-05T00:00:00Z" } },
                        "purchased": { "balance_usd": 0 } });
        let left = ollama(&v).unwrap();
        assert_eq!((left.limits.len(), left.credit.is_none()), (2, true));
        assert!(left.exhausted());
    }

    /// Another shape than the documented one gives nothing, never a zero that would frighten.
    #[test]
    fn what_is_not_understood_says_nothing() {
        for odd in [
            json!({}),
            json!([]),
            json!("ok"),
            json!({ "data": null }),
            json!({ "error": { "code": 1 } }),
        ] {
            for read in [deepseek, moonshot, novita, elevenlabs, minimax] {
                assert_eq!(read(&odd), None, "{odd}");
            }
            for read in [vercel, ollama] {
                assert_eq!(read(&odd), Some(Left::default()), "{odd}");
            }
        }
    }
}

//! Spending limits per card (ADR-0054).
//!
//! The person sets, for one saved card, what the assistant may pay with it: per payment, per day,
//! per week, per month (in the card owner's time zone, weeks from Monday) and in all, in any
//! combination, in one currency. They hold on top of purchase rules: a payment over one of them is
//! refused, never asked, whoever approved it, and they bind everyone the card is shared with
//! (what they pay counts too). Limits are written on screen by the card's owner, never by a tool.
//!
//! The card of a payment is the one the assistant filled from the vault on that site during the
//! request. When it cannot tell (no card filled, or several) and the person has limits on any card,
//! the payment is asked, never covered by a rule. A payment in another currency than the card's
//! limits is asked too: no conversion is guessed.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::ids::new_id;
use bragnan_db::{AuditEntry, Scope, Tx, audit, db_err, sqlx};
use bragnan_vault::broker;
use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

use crate::purchases::{format_amount, parse_amount};

/// A span a limit counts over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Period {
    /// Each payment on its own.
    Payment,
    /// Since midnight.
    Day,
    /// Since Monday.
    Week,
    /// Since the first of the month.
    Month,
    /// Since the limit's card was first used.
    Total,
}

impl Period {
    pub const ALL: [Period; 5] = [
        Period::Payment,
        Period::Day,
        Period::Week,
        Period::Month,
        Period::Total,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Period::Payment => "payment",
            Period::Day => "day",
            Period::Week => "week",
            Period::Month => "month",
            Period::Total => "total",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.as_str() == s)
    }

    /// The `date_trunc` unit of a calendar period.
    fn unit(self) -> Option<&'static str> {
        match self {
            Period::Day => Some("day"),
            Period::Week => Some("week"),
            Period::Month => Some("month"),
            Period::Payment | Period::Total => None,
        }
    }
}

/// The limits of one card as written: an amount per period, empty for none.
#[derive(Debug, Clone, Default)]
pub struct NewLimits {
    pub currency: String,
    pub payment: Option<String>,
    pub day: Option<String>,
    pub week: Option<String>,
    pub month: Option<String>,
    pub total: Option<String>,
}

impl NewLimits {
    fn amount(&self, p: Period) -> Option<&str> {
        match p {
            Period::Payment => self.payment.as_deref(),
            Period::Day => self.day.as_deref(),
            Period::Week => self.week.as_deref(),
            Period::Month => self.month.as_deref(),
            Period::Total => self.total.as_deref(),
        }
        .map(str::trim)
        .filter(|s| !s.is_empty())
    }
}

/// One limit and what counts against it now.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = CardLimit)]
pub struct Limit {
    /// `payment`, `day`, `week`, `month` or `total`.
    pub period: String,
    /// A decimal number.
    pub amount: String,
    /// Paid or reserved with this card in the period so far; none for `payment`.
    pub spent: Option<String>,
}

/// A card's limits.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = CardLimits)]
pub struct CardLimits {
    pub card_id: Uuid,
    /// ISO 4217 code of every limit of the card.
    pub currency: String,
    /// In the order payment, day, week, month, total.
    pub limits: Vec<Limit>,
}

fn entry<'a>(scope: Scope, action: &'a str, id: Uuid, metadata: serde_json::Value) -> AuditEntry<'a> {
    AuditEntry {
        tenant_id: Some(scope.tenant_id),
        actor_type: "user",
        actor_id: Some(scope.user_id),
        target_type: Some("secret"),
        target_id: Some(id.to_string()),
        metadata,
        ..AuditEntry::new(action, "success")
    }
}

/// Replaces the limits of a card of the caller's vault; none at all removes them.
pub async fn set(tx: &mut Tx, scope: Scope, card_id: Uuid, new: NewLimits) -> Result<CardLimits, Error> {
    let kind: Option<String> =
        sqlx::query_scalar("SELECT kind FROM secrets WHERE id = $1 AND owner_user_id = app_user()")
            .bind(card_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?;
    match kind.as_deref() {
        None => return Err(Error::not_found()),
        Some("card") => {}
        Some(_) => return Err(Error::new(ErrorKind::Validation, "Limits are for cards.")),
    }
    let mut amounts = Vec::new();
    for p in Period::ALL {
        if let Some(a) = new.amount(p) {
            amounts.push((
                p,
                parse_amount(a).ok_or_else(|| Error::field(p.as_str(), "invalid"))?,
            ));
        }
    }
    let currency = match bragnan_core::reference::currency(&new.currency) {
        Some(c) => c,
        None if amounts.is_empty() => String::new(),
        None => return Err(Error::field("currency", "invalid_currency")),
    };
    sqlx::query("DELETE FROM card_limits WHERE card_id = $1")
        .bind(card_id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    for (p, amount) in &amounts {
        sqlx::query(
            "INSERT INTO card_limits (id, tenant_id, user_id, card_id, period, amount, currency)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(new_id())
        .bind(scope.tenant_id)
        .bind(scope.user_id)
        .bind(card_id)
        .bind(p.as_str())
        .bind(amount)
        .bind(&currency)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    }
    let written: serde_json::Map<String, serde_json::Value> = amounts
        .iter()
        .map(|(p, a)| (p.as_str().to_owned(), json!(a)))
        .collect();
    audit(
        tx,
        entry(
            scope,
            "card_limits.set",
            card_id,
            json!({ "currency": currency, "limits": written }),
        ),
    )
    .await?;
    Ok(of(tx, card_id).await?.unwrap_or(CardLimits {
        card_id,
        currency,
        limits: Vec::new(),
    }))
}

#[derive(sqlx::FromRow)]
struct Row {
    card_id: Uuid,
    period: String,
    amount: i64,
    currency: String,
}

/// Paid or reserved with a card in a currency since the start of the current period (in the card
/// owner's time zone), by everyone who uses it, leaving out one call.
async fn spent(
    tx: &mut Tx,
    card_id: Uuid,
    currency: &str,
    p: Period,
    except_call: Option<&str>,
) -> Result<i64, Error> {
    sqlx::query_scalar("SELECT card_spent($1, $2, $3, $4)")
        .bind(card_id)
        .bind(currency)
        .bind(p.unit())
        .bind(except_call)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)
}

async fn shown(tx: &mut Tx, rows: Vec<Row>) -> Result<Vec<CardLimits>, Error> {
    let mut out: Vec<CardLimits> = Vec::new();
    for r in rows {
        let Some(p) = Period::parse(&r.period) else {
            continue;
        };
        let spent = match p {
            Period::Payment => None,
            _ => Some(format_amount(spent(tx, r.card_id, &r.currency, p, None).await?)),
        };
        let limit = Limit {
            period: r.period,
            amount: format_amount(r.amount),
            spent,
        };
        match out.last_mut().filter(|c| c.card_id == r.card_id) {
            Some(c) => c.limits.push(limit),
            None => out.push(CardLimits {
                card_id: r.card_id,
                currency: r.currency,
                limits: vec![limit],
            }),
        }
    }
    Ok(out)
}

const ORDER: &str = "array_position(ARRAY['payment', 'day', 'week', 'month', 'total'], period)";

/// The limits of every card of the caller that has some.
pub async fn list(tx: &mut Tx) -> Result<Vec<CardLimits>, Error> {
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT card_id, period, amount, currency FROM card_limits WHERE user_id = app_user()
         ORDER BY card_id, {ORDER}"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    shown(tx, rows).await
}

async fn of(tx: &mut Tx, card_id: Uuid) -> Result<Option<CardLimits>, Error> {
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT card_id, period, amount, currency FROM card_limits WHERE card_id = $1 ORDER BY {ORDER}"
    )))
    .bind(card_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(shown(tx, rows).await?.pop())
}

/// The card the assistant filled from the vault on this site during the request, when it filled
/// exactly one.
pub async fn card_of_run(tx: &mut Tx, run_id: Uuid, merchant: &str) -> Result<Option<Uuid>, Error> {
    let used: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT DISTINCT g.secret_id, g.site FROM secret_grants g JOIN secrets s ON s.id = g.secret_id
         WHERE g.run_id = $1 AND g.user_id = app_user() AND g.used_at IS NOT NULL AND s.kind = 'card'",
    )
    .bind(run_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let mut cards: Vec<Uuid> = used
        .into_iter()
        .filter(|(_, site)| broker::host_matches(site, merchant))
        .map(|(id, _)| id)
        .collect();
    cards.dedup();
    Ok(match cards.as_slice() {
        [one] => Some(*one),
        _ => None,
    })
}

/// What a card's limits make of a payment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// No limit applies: no card of the person has limits, or this card has none.
    Free,
    /// Within every limit of the card.
    Within,
    /// The person has card limits, and the card of this payment is not known: ask.
    UnknownCard,
    /// The card's limits are in another currency: ask, no conversion is guessed.
    OtherCurrency { currency: String },
    /// Over a limit: refused.
    Over {
        period: Period,
        limit: i64,
        spent: i64,
        currency: String,
    },
}

impl Verdict {
    /// Whether a purchase rule may still cover the payment without asking.
    pub fn may_skip_asking(&self) -> bool {
        matches!(self, Verdict::Free | Verdict::Within)
    }

    /// What the assistant is told when the payment is refused.
    pub fn refusal(&self) -> Option<String> {
        let Verdict::Over {
            period,
            limit,
            spent,
            currency,
        } = self
        else {
            return None;
        };
        let limit = format!("{} {currency}", format_amount(*limit));
        Some(match period {
            Period::Payment => format!(
                "Refused: this card's limit is {limit} per payment, set by the person. Do not try \
                 again; tell them."
            ),
            Period::Total => format!(
                "Refused: this card may pay {limit} in all and {} {currency} is already used, a limit \
                 set by the person. Do not try again; tell them.",
                format_amount(*spent)
            ),
            p => format!(
                "Refused: this card may pay {limit} per {} and {} {currency} is already used, a limit \
                 set by the person. Do not try again; tell them.",
                p.as_str(),
                format_amount(*spent)
            ),
        })
    }
}

/// Checks a payment against its card's limits, whoever uses the card. With `lock`, the card stays
/// locked until the transaction ends, so two payments never share the last room under a limit;
/// `except_call` leaves the payment's own reservation out of what is counted.
pub async fn check(
    tx: &mut Tx,
    card_id: Option<Uuid>,
    currency: &str,
    amount: i64,
    except_call: Option<&str>,
    lock: bool,
) -> Result<Verdict, Error> {
    let Some(card_id) = card_id else {
        let any: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM card_limits)")
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?;
        return Ok(if any { Verdict::UnknownCard } else { Verdict::Free });
    };
    if lock {
        // An advisory lock: someone the card is shared with may not lock its owner's rows.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('card_limits:' || $1::text, 0))")
            .bind(card_id)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
    }
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT card_id, period, amount, currency FROM card_limits WHERE card_id = $1 ORDER BY {ORDER}"
    )))
    .bind(card_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let Some(first) = rows.first() else {
        return Ok(Verdict::Free);
    };
    if first.currency != currency {
        return Ok(Verdict::OtherCurrency {
            currency: first.currency.clone(),
        });
    }
    for r in &rows {
        let Some(p) = Period::parse(&r.period) else {
            continue;
        };
        let used = match p {
            Period::Payment => 0,
            _ => spent(tx, card_id, currency, p, except_call).await?,
        };
        if used + amount > r.amount {
            return Ok(Verdict::Over {
                period: p,
                limit: r.amount,
                spent: used,
                currency: r.currency.clone(),
            });
        }
    }
    Ok(Verdict::Within)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn periods_round_trip_and_only_calendar_ones_truncate() {
        for p in Period::ALL {
            assert_eq!(Period::parse(p.as_str()), Some(p));
        }
        assert_eq!(Period::parse("year"), None);
        assert_eq!(Period::Week.unit(), Some("week"));
        assert_eq!(Period::Total.unit(), None);
        assert_eq!(Period::Payment.unit(), None);
    }

    #[test]
    fn only_free_or_within_skip_asking_and_only_over_refuses() {
        let over = Verdict::Over {
            period: Period::Day,
            limit: 5000,
            spent: 4000,
            currency: "EUR".into(),
        };
        assert!(Verdict::Free.may_skip_asking() && Verdict::Within.may_skip_asking());
        assert!(!Verdict::UnknownCard.may_skip_asking());
        assert!(!over.may_skip_asking());
        let said = over.refusal().expect("refused");
        assert!(
            said.contains("50.00 EUR per day") && said.contains("40.00 EUR"),
            "{said}"
        );
        assert!(Verdict::Within.refusal().is_none());
        let per_payment = Verdict::Over {
            period: Period::Payment,
            limit: 2000,
            spent: 0,
            currency: "USD".into(),
        };
        let said = per_payment.refusal().expect("refused");
        assert!(said.contains("20.00 USD per payment"), "{said}");
    }
}

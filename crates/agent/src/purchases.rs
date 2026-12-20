//! Purchase rules and the record of purchases (ADR-0054).
//!
//! A purchase rule is the person's standing approval for payments the assistant makes with
//! `browser_act` `pay`: on one merchant site (and its subdomains), optionally for a product the
//! page must show, in one currency, up to a maximum amount, optionally until a date and under a
//! monthly cap. Rules are written on screen, never by a tool: what the model writes never widens
//! its own scope (ADR-0009).
//!
//! Every purchase attempt is recorded once per tool call (its idempotency key): what was bought,
//! where, for how much, the rule that covered it or the person's approval, and what happened.
//! Amounts are kept in hundredths of the currency unit.

use bragnan_core::access::Capability;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::ids::new_id;
use bragnan_db::{AuditEntry, Scope, Tx, audit, db_err, sqlx};
use bragnan_vault::broker;
use serde::Serialize;

use crate::card_limits;
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

/// Rules one person may hold.
pub const MAX_RULES: i64 = 50;
/// Largest amount: one billion units.
const MAX_AMOUNT: i64 = 100_000_000_000;

/// An amount written with at most two decimals (`.` or `,`), in hundredths; `None` unless it is
/// positive and at most one billion.
pub fn parse_amount(s: &str) -> Option<i64> {
    let s = s.trim();
    let (whole, frac) = match s.split_once(['.', ',']) {
        Some((w, f)) => (w, f),
        None => (s, ""),
    };
    if whole.is_empty()
        || whole.len() > 12
        || frac.len() > 2
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || !frac.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let cents = match frac.len() {
        0 => 0,
        1 => frac.parse::<i64>().ok()? * 10,
        _ => frac.parse::<i64>().ok()?,
    };
    let v = whole.parse::<i64>().ok()?.checked_mul(100)?.checked_add(cents)?;
    (v > 0 && v <= MAX_AMOUNT).then_some(v)
}

/// Hundredths as a decimal number with two decimals.
pub fn format_amount(v: i64) -> String {
    format!("{}.{:02}", v / 100, v % 100)
}

/// A rule as written.
#[derive(Debug, Clone)]
pub struct NewRule {
    /// A host, or an address whose host is kept.
    pub merchant: String,
    pub product: Option<String>,
    pub max_amount: String,
    pub currency: String,
    pub monthly_cap: Option<String>,
    pub expires_at: Option<OffsetDateTime>,
}

/// A rule as listed, its amounts as decimal numbers.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = PurchaseRule)]
pub struct Rule {
    pub id: Uuid,
    /// The site (and its subdomains).
    pub merchant: String,
    /// Words the page or its address must show.
    pub product: Option<String>,
    pub max_amount: String,
    pub currency: String,
    pub monthly_cap: Option<String>,
    /// Covered by this rule since the start of the month (UTC).
    pub spent_this_month: String,
    #[serde(with = "time::serde::rfc3339::option")]
    pub expires_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

#[derive(sqlx::FromRow)]
struct RuleRow {
    id: Uuid,
    merchant: String,
    product: Option<String>,
    max_amount: i64,
    currency: String,
    monthly_cap: Option<i64>,
    spent: i64,
    expires_at: Option<OffsetDateTime>,
    created_at: OffsetDateTime,
}

impl From<RuleRow> for Rule {
    fn from(r: RuleRow) -> Self {
        Rule {
            id: r.id,
            merchant: r.merchant,
            product: r.product,
            max_amount: format_amount(r.max_amount),
            currency: r.currency,
            monthly_cap: r.monthly_cap.map(format_amount),
            spent_this_month: format_amount(r.spent),
            expires_at: r.expires_at,
            created_at: r.created_at,
        }
    }
}

/// What a rule has covered this month: reserved, paid or waiting for the bank; failed payments
/// give their room back.
const SPENT: &str = "(SELECT COALESCE(sum(a.amount), 0)::bigint FROM purchase_attempts a
       WHERE a.rule_id = r.id AND a.status IN ('approved', 'submitted', 'bank_confirmation')
         AND a.created_at >= date_trunc('month', now() AT TIME ZONE 'UTC') AT TIME ZONE 'UTC')";

const RULE_COLUMNS: &str =
    "r.id, r.merchant, r.product, r.max_amount, r.currency, r.monthly_cap, r.expires_at, r.created_at";

fn entry<'a>(scope: Scope, action: &'a str, id: Uuid, metadata: serde_json::Value) -> AuditEntry<'a> {
    AuditEntry {
        tenant_id: Some(scope.tenant_id),
        actor_type: "user",
        actor_id: Some(scope.user_id),
        target_type: Some("purchase_rule"),
        target_id: Some(id.to_string()),
        metadata,
        ..AuditEntry::new(action, "success")
    }
}

/// The lowercase host of a site given as a host or an address.
pub fn merchant_host(site: &str) -> Option<String> {
    let host = crate::tools::credentials::host_of(site)?;
    let ok = !host.is_empty()
        && host.len() <= 253
        && host.contains('.')
        && host
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-');
    ok.then_some(host)
}

/// Writes a rule for the caller.
pub async fn create(tx: &mut Tx, scope: Scope, new: NewRule) -> Result<Rule, Error> {
    let merchant = (!new.merchant.trim().contains(' '))
        .then(|| merchant_host(&new.merchant))
        .flatten()
        .ok_or_else(|| Error::field("merchant", "invalid"))?;
    let product = new.product.map(|p| p.trim().to_owned()).filter(|p| !p.is_empty());
    if product.as_ref().is_some_and(|p| p.chars().count() > 200) {
        return Err(Error::field("product", "too_long"));
    }
    let max_amount = parse_amount(&new.max_amount).ok_or_else(|| Error::field("max_amount", "invalid"))?;
    let currency = bragnan_core::reference::currency(&new.currency)
        .ok_or_else(|| Error::field("currency", "invalid_currency"))?;
    let monthly_cap = match new
        .monthly_cap
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        None => None,
        Some(c) => Some(
            parse_amount(c)
                .filter(|c| *c >= max_amount)
                .ok_or_else(|| Error::field("monthly_cap", "invalid"))?,
        ),
    };
    if new.expires_at.is_some_and(|e| e <= OffsetDateTime::now_utc()) {
        return Err(Error::field("expires_at", "past"));
    }
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM purchase_rules WHERE user_id = app_user()")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    if count >= MAX_RULES {
        return Err(Error::new(
            ErrorKind::Conflict,
            format!("At most {MAX_RULES} purchase rules: remove one first."),
        ));
    }
    let id = new_id();
    sqlx::query(
        "INSERT INTO purchase_rules (id, tenant_id, user_id, merchant, product, max_amount, currency, monthly_cap, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(&merchant)
    .bind(&product)
    .bind(max_amount)
    .bind(&currency)
    .bind(monthly_cap)
    .bind(new.expires_at)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    audit(
        tx,
        entry(
            scope,
            "purchase_rule.create",
            id,
            json!({ "merchant": merchant, "currency": currency, "max_amount": max_amount }),
        ),
    )
    .await?;
    get(tx, id).await
}

async fn get(tx: &mut Tx, id: Uuid) -> Result<Rule, Error> {
    let row: Option<RuleRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {RULE_COLUMNS}, {SPENT} AS spent FROM purchase_rules r WHERE r.id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    row.map(Rule::from).ok_or_else(Error::not_found)
}

/// The caller's rules, newest first.
pub async fn list(tx: &mut Tx) -> Result<Vec<Rule>, Error> {
    let rows: Vec<RuleRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {RULE_COLUMNS}, {SPENT} AS spent FROM purchase_rules r ORDER BY r.created_at DESC"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(rows.into_iter().map(Rule::from).collect())
}

/// Removes one of the caller's rules; what it covered stays recorded.
pub async fn delete(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<(), Error> {
    let done = sqlx::query("DELETE FROM purchase_rules WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?
        .rows_affected();
    if done == 0 {
        return Err(Error::not_found());
    }
    audit(tx, entry(scope, "purchase_rule.delete", id, json!({}))).await
}

/// Whether an active rule of the caller is for this site: card handles and card fills there go
/// through without asking (ADR-0054); the payment itself is checked by [`reserve`].
pub async fn covers_site(tx: &mut Tx, host: &str) -> Result<bool, Error> {
    let merchants: Vec<String> = sqlx::query_scalar(
        "SELECT merchant FROM purchase_rules WHERE expires_at IS NULL OR expires_at > now()",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(merchants.iter().any(|m| broker::host_matches(m, host)))
}

/// Whether an active rule of the caller covers this amount on this site: a virtual card for it is
/// made without asking (ADR-0079); the payment itself is checked again by [`reserve`].
pub async fn covers(tx: &mut Tx, host: &str, currency: &str, amount: i64) -> Result<bool, Error> {
    let merchants: Vec<String> = sqlx::query_scalar(
        "SELECT merchant FROM purchase_rules
         WHERE currency = $1 AND max_amount >= $2 AND (expires_at IS NULL OR expires_at > now())",
    )
    .bind(currency)
    .bind(amount)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(merchants.iter().any(|m| broker::host_matches(m, host)))
}

/// The products of the active rules for this site, currency and amount: what the page must show
/// for one of them to cover the payment.
pub async fn products(tx: &mut Tx, host: &str, currency: &str, amount: i64) -> Result<Vec<String>, Error> {
    let rows: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT merchant, product FROM purchase_rules
         WHERE currency = $1 AND max_amount >= $2 AND (expires_at IS NULL OR expires_at > now())",
    )
    .bind(currency)
    .bind(amount)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let mut out: Vec<String> = rows
        .into_iter()
        .filter(|(m, _)| broker::host_matches(m, host))
        .filter_map(|(_, p)| p)
        .collect();
    out.sort();
    out.dedup();
    Ok(out)
}

/// A payment the assistant is about to make.
#[derive(Debug, Clone)]
pub struct NewAttempt {
    pub run_id: Uuid,
    /// The tool call's idempotency key: one record per call, whatever the retries.
    pub call_key: String,
    /// The host of the page that takes the payment.
    pub merchant: String,
    pub product: String,
    /// In hundredths.
    pub amount: i64,
    pub currency: String,
    /// The vault card filled for it, when the assistant filled exactly one on that site.
    pub card_id: Option<Uuid>,
}

/// What became of a payment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Waiting for the person's approval (and then approved, declined or left unanswered).
    Asked,
    /// Approved by the person or covered by a rule; about to be paid.
    Approved,
    /// The pay button was clicked.
    Submitted,
    /// The bank asks the person to confirm (3-D Secure): handed over.
    BankConfirmation,
    /// The page refused it (amount not shown, another site, no such button…).
    Failed,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Asked => "asked",
            Status::Approved => "approved",
            Status::Submitted => "submitted",
            Status::BankConfirmation => "bank_confirmation",
            Status::Failed => "failed",
        }
    }
}

async fn insert(
    tx: &mut Tx,
    scope: Scope,
    a: &NewAttempt,
    rule: Option<Uuid>,
    status: Status,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO purchase_attempts
             (id, tenant_id, user_id, run_id, call_key, merchant, product, amount, currency, rule_id, by_rule, status, card_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
         ON CONFLICT (tenant_id, call_key) DO NOTHING",
    )
    .bind(new_id())
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(a.run_id)
    .bind(&a.call_key)
    .bind(&a.merchant)
    .bind(a.product.chars().take(200).collect::<String>())
    .bind(a.amount)
    .bind(&a.currency)
    .bind(rule)
    .bind(rule.is_some())
    .bind(status.as_str())
    .bind(a.card_id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// Whether a rule covers this payment, and which: same site or a subdomain, same currency, amount
/// at most its maximum, its product shown (`shown`), not expired, and room under its monthly cap
/// for this amount. The covering rule is locked while the amount is reserved, so two runs never
/// share the last room under a cap. A rule never covers a payment its card's limits do not let
/// through without asking (unknown card, other currency, over a limit). Not covered, the payment
/// is recorded as asked. A call asked again gets the answer it got the first time.
pub async fn reserve(
    tx: &mut Tx,
    scope: Scope,
    a: &NewAttempt,
    shown: &(dyn Fn(&str) -> bool + Sync),
) -> Result<Option<Uuid>, Error> {
    let before: Option<(Option<Uuid>, bool, String)> =
        sqlx::query_as("SELECT rule_id, by_rule, status FROM purchase_attempts WHERE call_key = $1")
            .bind(&a.call_key)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?;
    if let Some((rule, by_rule, _)) = before {
        return Ok(rule.filter(|_| by_rule));
    }
    let card = card_limits::check(tx, a.card_id, &a.currency, a.amount, None, true).await?;
    if !card.may_skip_asking() {
        insert(tx, scope, a, None, Status::Asked).await?;
        return Ok(None);
    }
    let rows: Vec<RuleRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {RULE_COLUMNS}, 0::bigint AS spent FROM purchase_rules r
         WHERE r.currency = $1 AND r.max_amount >= $2 AND (r.expires_at IS NULL OR r.expires_at > now())
         ORDER BY r.max_amount, r.created_at
         FOR UPDATE"
    )))
    .bind(&a.currency)
    .bind(a.amount)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    for r in rows {
        if !broker::host_matches(&r.merchant, &a.merchant) {
            continue;
        }
        if r.product.as_deref().is_some_and(|p| !shown(p)) {
            continue;
        }
        if let Some(cap) = r.monthly_cap {
            let spent: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT {SPENT} FROM purchase_rules r WHERE r.id = $1"
            )))
            .bind(r.id)
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?;
            if spent + a.amount > cap {
                continue;
            }
        }
        insert(tx, scope, a, Some(r.id), Status::Approved).await?;
        return Ok(Some(r.id));
    }
    insert(tx, scope, a, None, Status::Asked).await?;
    Ok(None)
}

/// Records a payment the person is asked about (the page does not show what a rule needs).
pub async fn ask(tx: &mut Tx, scope: Scope, a: &NewAttempt) -> Result<(), Error> {
    insert(tx, scope, a, None, Status::Asked).await
}

/// A payment over one of its card's limits is refused, whoever approved it: recorded as failed
/// (`card_limit`), with what the assistant is told. The limits stay locked until the transaction
/// ends.
pub async fn over_card_limit(tx: &mut Tx, scope: Scope, a: &NewAttempt) -> Result<Option<String>, Error> {
    // Whatever their rules say, a role may not let them buy (ADR-0096).
    if !bragnan_db::can(tx, Capability::Payments).await? {
        return Ok(Some(
            "Their role on this instance does not allow payments: nothing was paid. An administrator can \
             change it."
                .into(),
        ));
    }
    let card = card_limits::check(tx, a.card_id, &a.currency, a.amount, Some(&a.call_key), true).await?;
    let Some(refused) = card.refusal() else {
        return Ok(None);
    };
    insert(tx, scope, a, None, Status::Failed).await?;
    finish(tx, &a.call_key, Status::Failed, Some(CARD_LIMIT)).await?;
    Ok(Some(refused))
}

/// The payment is going ahead: recorded as approved by the person when no rule reserved it, once
/// its card's limits are checked again (`Err` with what the assistant is told when over one).
pub async fn begin(tx: &mut Tx, scope: Scope, a: &NewAttempt) -> Result<Result<(), String>, Error> {
    if let Some(refused) = over_card_limit(tx, scope, a).await? {
        return Ok(Err(refused));
    }
    insert(tx, scope, a, None, Status::Approved).await?;
    sqlx::query(
        "UPDATE purchase_attempts SET status = 'approved', updated_at = now()
         WHERE call_key = $1 AND status = 'asked'",
    )
    .bind(&a.call_key)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(Ok(()))
}

/// The reason of a payment refused by its card's limits.
pub const CARD_LIMIT: &str = "card_limit";

/// What became of the payment of a call. `reason` is a short code, never page content.
pub async fn finish(tx: &mut Tx, call_key: &str, status: Status, reason: Option<&str>) -> Result<(), Error> {
    sqlx::query(
        "UPDATE purchase_attempts SET status = $2, reason = $3, updated_at = now() WHERE call_key = $1",
    )
    .bind(call_key)
    .bind(status.as_str())
    .bind(reason.map(|r| r.chars().take(100).collect::<String>()))
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// One purchase attempt as the person sees it.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = PurchaseAttempt)]
pub struct Attempt {
    pub id: Uuid,
    pub run_id: Option<Uuid>,
    #[serde(skip)]
    pub call_key: String,
    pub merchant: String,
    pub product: String,
    /// A decimal number.
    pub amount: String,
    pub currency: String,
    pub rule_id: Option<Uuid>,
    /// The vault card it was paid with, when known.
    pub card_id: Option<Uuid>,
    /// A rule covered it (it may have been removed since).
    pub by_rule: bool,
    /// `asked`, `approved`, `submitted`, `bank_confirmation` or `failed`.
    pub status: String,
    pub reason: Option<String>,
    /// The person's answer when they were asked: `pending`, `approved`, `denied` or `expired`.
    pub approval: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// The caller's latest purchase attempts.
pub async fn attempts(tx: &mut Tx, limit: i64) -> Result<Vec<Attempt>, Error> {
    sqlx::query_as(
        "SELECT p.id, p.run_id, p.call_key, p.merchant, p.product,
                to_char(p.amount / 100, 'FM999999999990') || '.' || to_char(p.amount % 100, 'FM00') AS amount,
                p.currency, p.rule_id, p.card_id, p.by_rule, p.status, p.reason, ap.status::text AS approval, p.created_at
         FROM purchase_attempts p
         LEFT JOIN approvals ap ON ap.run_id = p.run_id AND p.call_key = p.run_id::text || ':' || ap.tool_call_id
         ORDER BY p.created_at DESC LIMIT $1",
    )
    .bind(limit.clamp(1, 500))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

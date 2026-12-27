//! Prices, usage accounting and budget holds (P-003, P-005, P-006; ADR-0010).
//!
//! - Prices are entered by people, dated, and never invented. A call's cost uses the price in
//!   force when it happened; without a known price the cost is unknown (`None`), not zero.
//! - Every model call writes one `usage_records` row: the provider's reported tokens, or an
//!   estimate (marked as such) when the provider reports nothing.
//! - Before a call, [`reserve`] holds its worst-case cost and tokens against every budget that
//!   applies (instance, workspace, user, agent); the strictest refuses. [`record`] writes the real
//!   usage, releases the hold and reports the alerts it raised, in one transaction.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::ids::new_id;
use bragnan_db::{Db, Scope, Tx, db_err, sqlx};
use serde::Serialize;
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::events;
use crate::protocol::EventType;
use crate::runs::Run;

/// Rough tokens for a text when a provider reports none (about 4 characters per token).
pub fn estimate_tokens(chars: usize) -> u64 {
    chars.div_ceil(4) as u64
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Price {
    pub id: Uuid,
    pub provider_id: Uuid,
    pub model: String,
    pub currency: String,
    /// Millionths of the currency unit per million tokens.
    pub input_per_mtok: i64,
    pub output_per_mtok: i64,
    pub cached_input_per_mtok: Option<i64>,
    /// Writing input to the provider's prompt cache; `None`: billed as normal input.
    pub cache_write_per_mtok: Option<i64>,
    /// What else is billed, for a model that creates (ADR-0086): see [`Unit`].
    pub unit: Option<String>,
    /// Millionths of the currency unit for one unit.
    pub per_unit: Option<i64>,
    #[serde(with = "time::serde::rfc3339")]
    pub effective_from: OffsetDateTime,
    pub note: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// How services bill what they create, besides or instead of tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Image,
    Second,
    File,
    ThousandCharacters,
}

impl Unit {
    pub const ALL: [Unit; 4] = [Unit::Image, Unit::Second, Unit::File, Unit::ThousandCharacters];

    pub fn as_str(self) -> &'static str {
        match self {
            Unit::Image => "image",
            Unit::Second => "second",
            Unit::File => "file",
            Unit::ThousandCharacters => "thousand_characters",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|u| u.as_str() == s)
    }
}

/// What a call created, in every unit it may be billed by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Made {
    pub makes: bragnan_providers::ModelUse,
    pub files: u32,
    /// How long it was asked to last.
    pub seconds: Option<u32>,
    pub characters: u32,
    /// What the service says it cost, in millionths of a US dollar.
    pub usd_micros: Option<i64>,
}

impl Made {
    /// How many of `unit` it is; `None` when it is not known (a length nobody asked for).
    pub fn count(&self, unit: Unit) -> Option<i64> {
        Some(match unit {
            Unit::Image | Unit::File => i64::from(self.files),
            Unit::Second => i64::from(self.seconds?) * i64::from(self.files),
            Unit::ThousandCharacters => i64::from(self.characters.div_ceil(1_000)),
        })
    }

    /// The unit such a creation is counted in when its price does not say.
    fn natural(&self) -> Unit {
        use bragnan_providers::ModelUse;
        match self.makes {
            ModelUse::Image => Unit::Image,
            ModelUse::Video | ModelUse::Transcription if self.seconds.is_some() => Unit::Second,
            ModelUse::Speech => Unit::ThousandCharacters,
            _ => Unit::File,
        }
    }
}

const PRICE_COLUMNS: &str = "id, provider_id, model, currency, input_per_mtok, output_per_mtok,
     cached_input_per_mtok, cache_write_per_mtok, unit, per_unit, effective_from, note, created_at";

/// Tokens of one model call. `tokens_in` includes cached input and cache writes; `tokens_out`
/// includes reasoning.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CallUsage {
    pub tokens_in: u64,
    pub tokens_out: u64,
    /// Input read from the provider's prompt cache.
    pub cached: u64,
    /// Input written to the provider's prompt cache.
    pub cache_write: u64,
    pub reasoning: u64,
    pub estimated: bool,
    /// What it created, for a model that creates.
    pub made: Option<Made>,
    /// What the service says the call cost, in millionths of a US dollar.
    pub usd_micros: Option<i64>,
}

impl Price {
    /// Cost in millionths of the currency unit, rounded up (never under-reports).
    pub fn cost(&self, u: &CallUsage) -> i64 {
        let cached = u.cached.min(u.tokens_in) as i128;
        let written = u.cache_write.min(u.tokens_in - cached as u64) as i128;
        let fresh = u.tokens_in as i128 - cached - written;
        let cached_rate = self.cached_input_per_mtok.unwrap_or(self.input_per_mtok) as i128;
        let write_rate = self.cache_write_per_mtok.unwrap_or(self.input_per_mtok) as i128;
        let total = fresh * self.input_per_mtok as i128
            + cached * cached_rate
            + written * write_rate
            + u.tokens_out as i128 * self.output_per_mtok as i128;
        let units = u
            .made
            .zip(self.unit.as_deref().and_then(Unit::parse))
            .and_then(|(m, unit)| m.count(unit))
            .unwrap_or(0) as i128;
        let micros = (total + 999_999) / 1_000_000 + units * self.per_unit.unwrap_or(0) as i128;
        micros.clamp(0, i64::MAX as i128) as i64
    }
}

pub async fn instance_currency(tx: &mut Tx) -> Result<String, Error> {
    Ok(sqlx::query_scalar("SELECT currency FROM instance_settings")
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?
        .unwrap_or_else(|| "USD".into()))
}

/// The price in force for `model` of `provider_id` at `at`.
pub async fn price_at(
    tx: &mut Tx,
    provider_id: Uuid,
    model: &str,
    at: OffsetDateTime,
) -> Result<Option<Price>, Error> {
    sqlx::query_as::<_, Price>(sqlx::AssertSqlSafe(format!(
        "SELECT {PRICE_COLUMNS} FROM model_prices
         WHERE provider_id = $1 AND model = $2 AND effective_from <= $3
         ORDER BY effective_from DESC, created_at DESC LIMIT 1"
    )))
    .bind(provider_id)
    .bind(model)
    .bind(at)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn list_prices(tx: &mut Tx) -> Result<Vec<Price>, Error> {
    sqlx::query_as::<_, Price>(sqlx::AssertSqlSafe(format!(
        "SELECT {PRICE_COLUMNS} FROM model_prices ORDER BY provider_id, model, effective_from DESC LIMIT 1000"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

#[derive(Debug, Clone)]
pub struct NewPrice {
    pub provider_id: Uuid,
    pub model: String,
    pub input_per_mtok: i64,
    pub output_per_mtok: i64,
    pub cached_input_per_mtok: Option<i64>,
    pub cache_write_per_mtok: Option<i64>,
    pub per_unit: Option<(Unit, i64)>,
    pub effective_from: Option<OffsetDateTime>,
    pub note: Option<String>,
}

/// Maximum accepted price: 1,000 currency units per million tokens (catches unit mistakes).
const MAX_PRICE_MICROS_PER_MTOK: i64 = 1_000_000_000;
/// And 1,000 for one image, second, file or thousand characters.
const MAX_PRICE_MICROS_PER_UNIT: i64 = 1_000_000_000;

fn rls_denied(e: sqlx::Error) -> Error {
    match e.as_database_error().and_then(|d| d.code()) {
        Some(code) if code == "42501" => Error::new(
            ErrorKind::Forbidden,
            "You cannot change this. Ask an administrator.",
        ),
        _ => db_err(e),
    }
}

/// Adds a dated price. Prices are in the instance currency (no conversion is ever guessed).
pub async fn add_price(tx: &mut Tx, scope: Scope, p: NewPrice) -> Result<Price, Error> {
    let model = p.model.trim();
    if model.is_empty() || model.chars().count() > 200 {
        return Err(Error::field("model", "invalid"));
    }
    for (field, v) in [
        ("input_per_mtok", Some(p.input_per_mtok)),
        ("output_per_mtok", Some(p.output_per_mtok)),
        ("cached_input_per_mtok", p.cached_input_per_mtok),
        ("cache_write_per_mtok", p.cache_write_per_mtok),
    ] {
        if let Some(v) = v
            && !(0..=MAX_PRICE_MICROS_PER_MTOK).contains(&v)
        {
            return Err(Error::field(field, "out_of_range"));
        }
    }
    if p.per_unit
        .is_some_and(|(_, v)| !(0..=MAX_PRICE_MICROS_PER_UNIT).contains(&v))
    {
        return Err(Error::field("per_unit", "out_of_range"));
    }
    let note = p.note.map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
    if note.as_ref().is_some_and(|n| n.chars().count() > 200) {
        return Err(Error::field("note", "too_long"));
    }
    let visible: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM model_providers WHERE id = $1)")
        .bind(p.provider_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    if !visible {
        return Err(Error::not_found());
    }
    let currency = instance_currency(tx).await?;
    sqlx::query_as::<_, Price>(sqlx::AssertSqlSafe(format!(
        "INSERT INTO model_prices (id, tenant_id, provider_id, model, currency, input_per_mtok, output_per_mtok,
                                   cached_input_per_mtok, cache_write_per_mtok, effective_from, note, created_by,
                                   unit, per_unit)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, coalesce($10, now()), $11, $12, $13, $14)
         RETURNING {PRICE_COLUMNS}"
    )))
    .bind(new_id())
    .bind(scope.tenant_id)
    .bind(p.provider_id)
    .bind(model)
    .bind(currency)
    .bind(p.input_per_mtok)
    .bind(p.output_per_mtok)
    .bind(p.cached_input_per_mtok)
    .bind(p.cache_write_per_mtok)
    .bind(p.effective_from)
    .bind(note)
    .bind(scope.user_id)
    .bind(p.per_unit.map(|(u, _)| u.as_str()))
    .bind(p.per_unit.map(|(_, v)| v))
    .fetch_one(&mut **tx)
    .await
    .map_err(rls_denied)
}

pub async fn delete_price(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    let n = sqlx::query("DELETE FROM model_prices WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(rls_denied)?
        .rows_affected();
    if n == 0 {
        return Err(Error::not_found());
    }
    Ok(())
}

/// A budget that refused a hold, or raised an alert.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BudgetHit {
    pub budget_id: Uuid,
    /// `instance`, `workspace`, `user` or `agent`; `role` for what the role of the person lets them
    /// spend, `request` for what it lets one request cost (ADR-0096).
    pub scope: String,
    /// `day`, `week`, `month` or `total`.
    pub period: String,
    pub limit_micros: Option<i64>,
    pub limit_tokens: Option<i64>,
    pub spent_micros: i64,
    pub spent_tokens: i64,
}

impl BudgetHit {
    /// Plain-language reason, for the user and the run's final message.
    pub fn describe(&self) -> String {
        if self.scope == "request" {
            return "this request reached the most your role lets one request cost".into();
        }
        let whose = match self.scope.as_str() {
            "instance" => "this instance's",
            "workspace" => "this workspace's",
            "agent" => "your agent's",
            "role" => "your role's",
            _ => "your",
        };
        let period = match self.period.as_str() {
            "day" => "daily ",
            "week" => "weekly ",
            "month" => "monthly ",
            _ => "",
        };
        format!("{whose} {period}budget is used up")
    }

    /// Who can raise it, in words for the person.
    pub fn raise(&self) -> &'static str {
        match self.scope.as_str() {
            "role" | "request" => "An administrator can raise it in Administration → Roles.",
            _ => "It can be raised in My Bragnan → Budgets.",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hold {
    Granted(Uuid),
    Refused(BudgetHit),
}

type HitRow = (
    Option<Uuid>,
    Option<Uuid>,
    Option<String>,
    Option<String>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
);

/// Holds the worst-case cost and tokens of a call before making it.
pub async fn reserve(db: &Db, scope: Scope, run_id: Uuid, micros: i64, tokens: i64) -> Result<Hold, Error> {
    let mut tx = db.scoped(scope).await?;
    let row: HitRow = sqlx::query_as(
        "SELECT reservation_id, budget_id, scope, period, limit_micros, limit_tokens,
                spent_micros, spent_tokens
         FROM budget_reserve($1, $2, $3)",
    )
    .bind(run_id)
    .bind(micros.max(0))
    .bind(tokens.max(0))
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(match row {
        (Some(id), ..) => Hold::Granted(id),
        (None, Some(budget_id), scope, period, limit_micros, limit_tokens, spent_micros, spent_tokens) => {
            Hold::Refused(BudgetHit {
                budget_id,
                scope: scope.unwrap_or_default(),
                period: period.unwrap_or_default(),
                limit_micros,
                limit_tokens,
                spent_micros: spent_micros.unwrap_or(0),
                spent_tokens: spent_tokens.unwrap_or(0),
            })
        }
        _ => {
            return Err(Error::new(
                ErrorKind::Internal,
                "budget_reserve returned no decision",
            ));
        }
    })
}

/// Whether the request `run_id` has a budget of its own that nothing counts against: a call it (or a
/// helper) made has no known cost. A model of one's own costs nothing: its calls do not count.
pub async fn budget_is_blind(db: &Db, scope: Scope, run_id: Uuid) -> Result<bool, Error> {
    let mut tx = db.scoped(scope).await?;
    let blind = sqlx::query_scalar(
        "SELECT EXISTS (
             SELECT 1 FROM runs root
             JOIN runs r ON r.id = root.id OR r.parent_run_id = root.id
             JOIN usage_records u ON u.run_id = r.id
             JOIN model_providers p ON p.id = u.provider_id
             WHERE root.id = $1 AND root.budget_micros IS NOT NULL AND NOT root.conclude
               AND u.cost_micros IS NULL AND p.kind <> ALL($2))",
    )
    .bind(run_id)
    .bind(
        bragnan_providers::ProviderKind::ALL
            .iter()
            .filter(|k| k.is_local())
            .map(|k| k.as_str().to_owned())
            .collect::<Vec<_>>(),
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(blind)
}

type AlertRow = (Uuid, String, String, String, Option<i64>, Option<i64>, i64, i64);

/// What [`record`] wrote.
#[derive(Debug, Clone)]
pub struct Recorded {
    pub cost_micros: Option<i64>,
    pub currency: String,
    pub alerts: Vec<(String, BudgetHit)>,
}

pub struct CallRecord<'a> {
    pub run: &'a Run,
    pub step_id: Option<Uuid>,
    pub provider_id: Option<Uuid>,
    pub model: &'a str,
    pub usage: CallUsage,
    pub reservation: Option<Uuid>,
}

/// Whose call it is, and what it was made for.
struct Of {
    workspace_id: Uuid,
    agent_id: Uuid,
    run_id: Option<Uuid>,
    step_id: Option<Uuid>,
}

/// What a line of usage says: the cost, its currency, and how many of what was created.
type Written = (Option<i64>, String, Option<(Unit, i64)>);

async fn write(
    tx: &mut Tx,
    scope: Scope,
    of: Of,
    provider_id: Option<Uuid>,
    model: &str,
    u: &CallUsage,
) -> Result<Written, Error> {
    let currency = instance_currency(tx).await?;
    let price = match provider_id {
        Some(p) => price_at(tx, p, model, OffsetDateTime::now_utc()).await?,
        None => None,
    };
    let price = price.filter(|p| p.currency == currency);
    // Some services say what a call or a creation cost, in dollars: used when nobody entered a price.
    let said = u
        .usd_micros
        .or(u.made.and_then(|m| m.usd_micros))
        .filter(|_| currency == "USD");
    let cost = price.as_ref().map(|p| p.cost(u)).or(said);
    let unit = u.made.map(|m| {
        let unit = price.as_ref().and_then(|p| Unit::parse(p.unit.as_deref()?));
        let unit = unit.unwrap_or_else(|| m.natural());
        (unit, m.count(unit).unwrap_or(i64::from(m.files)))
    });
    sqlx::query(
        "INSERT INTO usage_records (id, tenant_id, workspace_id, user_id, agent_id, run_id, step_id, provider_id,
                                    model, tokens_in, tokens_out, cached_tokens, cache_write_tokens, reasoning_tokens,
                                    estimated, cost_micros, currency, price_id, unit, units)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20)",
    )
    .bind(new_id())
    .bind(scope.tenant_id)
    .bind(of.workspace_id)
    .bind(scope.user_id)
    .bind(of.agent_id)
    .bind(of.run_id)
    .bind(of.step_id)
    .bind(provider_id)
    .bind(model)
    .bind(u.tokens_in as i64)
    .bind(u.tokens_out as i64)
    .bind(u.cached as i64)
    .bind(u.cache_write as i64)
    .bind(u.reasoning as i64)
    .bind(u.estimated)
    .bind(cost)
    .bind(&currency)
    .bind(price.as_ref().map(|p| p.id))
    .bind(unit.map(|(u, _)| u.as_str()))
    .bind(unit.map(|(_, n)| n))
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok((cost, currency, unit))
}

/// Records what the person's assistant used outside of any request (ADR-0203): their limits count it, and the cost is
/// given back with its currency.
pub async fn record_apart(
    db: &Db,
    scope: Scope,
    provider_id: Uuid,
    model: &str,
    usage: &CallUsage,
) -> Result<(Option<i64>, String), Error> {
    let mut tx = db.scoped(scope).await?;
    let (agent_id, workspace_id): (Uuid, Uuid) =
        sqlx::query_as("SELECT id, workspace_id FROM agents WHERE owner_user_id = $1")
            .bind(scope.user_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(db_err)?;
    let of = Of {
        workspace_id,
        agent_id,
        run_id: None,
        step_id: None,
    };
    let (cost, currency, _) = write(&mut tx, scope, of, Some(provider_id), model, usage).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((cost, currency))
}

/// Records a call's usage and cost, updates the run's totals, releases its hold and emits `usage`
/// and any `budget.alert` events, atomically.
pub async fn record(db: &Db, scope: Scope, c: CallRecord<'_>) -> Result<Recorded, Error> {
    let mut tx = db.scoped(scope).await?;
    let u = c.usage;
    let of = Of {
        workspace_id: c.run.workspace_id,
        agent_id: c.run.agent_id,
        run_id: Some(c.run.id),
        step_id: c.step_id,
    };
    let (cost, currency, unit) = write(&mut tx, scope, of, c.provider_id, c.model, &u).await?;
    sqlx::query(
        // The run's model is the one that answers, not one it creates with.
        "UPDATE runs SET model = CASE WHEN $6 THEN model ELSE $2 END, tokens_in = tokens_in + $3, tokens_out = tokens_out + $4,
             cost_micros = cost_micros + $5 WHERE id = $1",
    )
    .bind(c.run.id)
    .bind(c.model)
    .bind(u.tokens_in as i64)
    .bind(u.tokens_out as i64)
    .bind(cost.unwrap_or(0))
    .bind(u.made.is_some())
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    events::append(
        &mut tx,
        scope.tenant_id,
        c.run.id,
        c.step_id,
        EventType::Usage,
        json!({ "model": c.model, "tokens_in": u.tokens_in, "tokens_out": u.tokens_out,
                "cached_tokens": u.cached, "cache_write_tokens": u.cache_write, "reasoning_tokens": u.reasoning, "estimated": u.estimated,
                "cost_micros": cost, "currency": currency,
                "unit": unit.map(|(u, _)| u.as_str()), "units": unit.map(|(_, n)| n) }),
    )
    .await?;
    let rows: Vec<AlertRow> = sqlx::query_as(
        "SELECT budget_id, scope::text, period::text, level, limit_micros, limit_tokens, spent_micros, spent_tokens
         FROM budget_settle($1, $2)",
    )
    .bind(c.run.id)
    .bind(c.reservation)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    let mut alerts = Vec::new();
    for (budget_id, scope_s, period, level, limit_micros, limit_tokens, spent_micros, spent_tokens) in rows {
        let hit = BudgetHit {
            budget_id,
            scope: scope_s,
            period,
            limit_micros,
            limit_tokens,
            spent_micros,
            spent_tokens,
        };
        events::append(
            &mut tx,
            scope.tenant_id,
            c.run.id,
            None,
            EventType::BudgetAlert,
            json!({ "level": level, "budget": hit, "currency": currency }),
        )
        .await?;
        alerts.push((level, hit));
    }
    tx.commit().await.map_err(db_err)?;
    Ok(Recorded {
        cost_micros: cost,
        currency,
        alerts,
    })
}

/// Keeps a hold while a long creation is made.
pub async fn keep(db: &Db, scope: Scope, run_id: Uuid, reservation: Uuid) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    sqlx::query("SELECT budget_keep($1, $2)")
        .bind(run_id)
        .bind(reservation)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)
}

/// Releases a hold whose call never happened (provider unreachable before any token).
pub async fn release(db: &Db, scope: Scope, run_id: Uuid, reservation: Uuid) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    sqlx::query("SELECT count(*) FROM budget_settle($1, $2)")
        .bind(run_id)
        .bind(reservation)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn price(input: i64, output: i64, cached: Option<i64>) -> Price {
        Price {
            id: Uuid::nil(),
            provider_id: Uuid::nil(),
            model: "m".into(),
            currency: "USD".into(),
            input_per_mtok: input,
            output_per_mtok: output,
            cached_input_per_mtok: cached,
            cache_write_per_mtok: None,
            unit: None,
            per_unit: None,
            effective_from: OffsetDateTime::UNIX_EPOCH,
            note: None,
            created_at: OffsetDateTime::UNIX_EPOCH,
        }
    }

    #[test]
    fn cost_uses_cached_rate_and_rounds_up() {
        // $3 / $15 per Mtok, cached $0.30.
        let p = price(3_000_000, 15_000_000, Some(300_000));
        let u = CallUsage {
            tokens_in: 1_000,
            tokens_out: 500,
            cached: 400,
            ..CallUsage::default()
        };
        // 600*3 + 400*0.3 + 500*15 = 1800 + 120 + 7500 = 9420 micro-dollars.
        assert_eq!(p.cost(&u), 9_420);
        let tiny = CallUsage {
            tokens_in: 1,
            ..CallUsage::default()
        };
        assert_eq!(p.cost(&tiny), 3);
        assert_eq!(
            price(1, 0, None).cost(&tiny),
            1,
            "rounded up, never zero for paid usage"
        );
        assert_eq!(price(0, 0, None).cost(&u), 0);
    }

    #[test]
    fn cached_tokens_never_exceed_input() {
        let p = price(1_000_000, 0, Some(0));
        let u = CallUsage {
            tokens_in: 10,
            cached: 50,
            ..CallUsage::default()
        };
        assert_eq!(p.cost(&u), 0);
    }

    #[test]
    fn cache_writes_use_their_rate_or_the_input_rate() {
        // $3 input, $3.75 cache write per Mtok.
        let mut p = price(3_000_000, 0, Some(300_000));
        let u = CallUsage {
            tokens_in: 1_000,
            cached: 200,
            cache_write: 500,
            ..CallUsage::default()
        };
        // Without a write price: 300*3 + 200*0.3 + 500*3 = 900 + 60 + 1500.
        assert_eq!(p.cost(&u), 2_460);
        p.cache_write_per_mtok = Some(3_750_000);
        // 900 + 60 + 500*3.75 = 2835.
        assert_eq!(p.cost(&u), 2_835);
    }

    #[test]
    fn creations_cost_what_their_unit_costs() {
        use bragnan_providers::ModelUse;
        let made = |makes, files, seconds, characters| CallUsage {
            made: Some(Made {
                makes,
                files,
                seconds,
                characters,
                usd_micros: None,
            }),
            ..CallUsage::default()
        };
        let per = |unit: Unit, micros: i64| Price {
            unit: Some(unit.as_str().into()),
            per_unit: Some(micros),
            ..price(0, 0, None)
        };
        let images = made(ModelUse::Image, 3, None, 40);
        assert_eq!(per(Unit::Image, 40_000).cost(&images), 120_000);
        let video = made(ModelUse::Video, 1, Some(8), 40);
        assert_eq!(per(Unit::Second, 70_000).cost(&video), 560_000);
        let speech = made(ModelUse::Speech, 1, None, 1_001);
        assert_eq!(per(Unit::ThousandCharacters, 10).cost(&speech), 20);
        // A length nobody asked for is not invented, and tokens add up with the rest.
        let unknown = made(ModelUse::Video, 1, None, 40);
        assert_eq!(per(Unit::Second, 70_000).cost(&unknown), 0);
        let mut both = price(5_000_000, 0, None);
        both.unit = Some("image".into());
        both.per_unit = Some(40_000);
        let usage = CallUsage {
            tokens_in: 1_000,
            ..images
        };
        assert_eq!(both.cost(&usage), 125_000);
        assert!(Unit::ALL.iter().all(|u| Unit::parse(u.as_str()) == Some(*u)));
    }

    #[test]
    fn estimates_round_up() {
        assert_eq!(estimate_tokens(0), 0);
        assert_eq!(estimate_tokens(1), 1);
        assert_eq!(estimate_tokens(8), 2);
        assert_eq!(estimate_tokens(9), 3);
    }

    #[test]
    fn hits_are_described_plainly() {
        let hit = BudgetHit {
            budget_id: Uuid::nil(),
            scope: "workspace".into(),
            period: "day".into(),
            limit_micros: Some(1),
            limit_tokens: None,
            spent_micros: 1,
            spent_tokens: 0,
        };
        assert_eq!(hit.describe(), "this workspace's daily budget is used up");
    }
}

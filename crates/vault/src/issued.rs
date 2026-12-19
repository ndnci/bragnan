//! Virtual cards Bragnan made for one purchase (ADR-0079).
//!
//! A card is made at the person's issuer with a limit of the purchase's amount, and kept as a
//! vault item of kind `card` whose sealed content is only this record's id: the browser fills a
//! checkout from it through a handle like any saved card, and its number, code and expiry are read
//! from the issuer at that moment ([`reveal`]), never stored. The item expires when the card is
//! closed. Cards close when their run is over, at the latest an hour after they were made, or when
//! the person closes them; a card that cannot be closed is tried again, with a growing delay.

use bragnan_cards::catalog;
use bragnan_cards::{Created, Failure, Spec};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::ids::new_id;
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err, sqlx};
use serde::Serialize;
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::crypto::Envelope;
use crate::issuers::{self, Session};
use crate::store::{self, NewSecret, SecretKind};

/// How long a card lives at most.
pub const LIFETIME: time::Duration = time::Duration::hours(1);
/// How long after its run ended a card stays open (a bank's confirmation, the order's page).
pub const AFTER_RUN: time::Duration = time::Duration::minutes(10);
/// How long the person has to approve a card in their issuer's app.
pub const APPROVAL: time::Duration = time::Duration::minutes(15);
/// Attempts at closing a card before it is left to the person.
pub const CLOSE_ATTEMPTS: i32 = 12;

/// A card, as the person and the assistant see it: never its number.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = IssuedCard)]
pub struct IssuedCard {
    pub id: Uuid,
    pub issuer_id: Uuid,
    /// The connection's label.
    pub issuer: String,
    /// The issuer, as in the catalog.
    pub kind: String,
    pub run_id: Option<Uuid>,
    /// The vault item a checkout is filled from, while the card is open.
    pub secret_id: Option<Uuid>,
    pub last4: Option<String>,
    pub merchant: String,
    /// A decimal number.
    pub amount: String,
    pub currency: String,
    /// `approval`, `active`, `frozen`, `closed` or `failed`.
    pub state: String,
    /// Why it was not made, or could not be closed: a stable code.
    pub error: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub close_after: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub closed_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

const COLUMNS: &str =
    "c.id, c.issuer_id, i.label AS issuer, i.kind, c.run_id, c.secret_id, c.last4, c.merchant,
     to_char(c.amount / 100, 'FM999999999990') || '.' || to_char(c.amount % 100, 'FM00') AS amount,
     c.currency, c.state, c.error, c.close_after, c.closed_at, c.created_at";

/// A card wanted for a purchase.
pub struct Request<'a> {
    pub run_id: Option<Uuid>,
    /// The tool call's key: one card per call, whatever the retries.
    pub call_key: &'a str,
    /// The checkout's site.
    pub merchant: &'a str,
    /// In hundredths.
    pub amount: i64,
    pub currency: &'a str,
    /// The connection to use; the default one when `None`.
    pub issuer: Option<Uuid>,
}

/// What came of asking for a card.
#[derive(Debug, Clone)]
pub struct Outcome {
    pub card: IssuedCard,
    /// Bragnan reads the number and fills the checkout; otherwise the person fills it in from
    /// their issuer's app.
    pub reveals_number: bool,
}

fn audit_entry(scope: Scope, action: &'static str, id: Uuid, metadata: Value) -> AuditEntry<'static> {
    AuditEntry {
        tenant_id: Some(scope.tenant_id),
        actor_type: "agent",
        actor_id: Some(scope.user_id),
        target_type: Some("issued_card"),
        target_id: Some(id.to_string()),
        metadata,
        ..AuditEntry::new(action, "success")
    }
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<IssuedCard, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM issued_cards c JOIN card_issuers i ON i.id = c.issuer_id WHERE c.id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

/// The caller's latest cards.
pub async fn list(tx: &mut Tx, limit: i64) -> Result<Vec<IssuedCard>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM issued_cards c JOIN card_issuers i ON i.id = c.issuer_id
         ORDER BY c.created_at DESC LIMIT $1"
    )))
    .bind(limit.clamp(1, 200))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// The card a vault item stands for, when it stands for one.
pub async fn of_secret(tx: &mut Tx, secret_id: Uuid) -> Result<Option<Uuid>, Error> {
    sqlx::query_scalar("SELECT id FROM issued_cards WHERE secret_id = $1")
        .bind(secret_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)
}

/// The spec a card was asked with, the same every time it is asked again (an issuer's approval
/// replays the very request).
fn spec(id: Uuid, merchant: &str, amount: i64, currency: &str, until: OffsetDateTime) -> Spec {
    Spec {
        label: format!("Bragnan {merchant}"),
        amount,
        currency: currency.to_owned(),
        merchant: merchant.to_owned(),
        until,
        idempotency_key: id.to_string(),
    }
}

async fn default_issuer(tx: &mut Tx) -> Result<Uuid, Error> {
    sqlx::query_scalar(
        "SELECT id FROM card_issuers WHERE status = 'active' ORDER BY is_default DESC, created_at LIMIT 1",
    )
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(|| Error::new(ErrorKind::NotFound, "no_issuer"))
}

/// Asks the issuer for a card for this purchase, or gives back the one this call already got.
pub async fn issue(db: &Db, env: &Envelope, scope: Scope, req: Request<'_>) -> Result<Outcome, Error> {
    if req.amount <= 0 || req.currency.len() != 3 || !req.currency.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err(Error::field("amount", "invalid"));
    }
    let mut tx = db.scoped(scope).await?;
    let before: Option<Uuid> = sqlx::query_scalar("SELECT id FROM issued_cards WHERE call_key = $1")
        .bind(req.call_key)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?;
    if let Some(id) = before {
        tx.commit().await.map_err(db_err)?;
        return resume(db, env, scope, id).await;
    }
    let issuer_id = match req.issuer {
        Some(id) => id,
        None => default_issuer(&mut tx).await?,
    };
    let connection = issuers::get(&mut tx, issuer_id).await?;
    if connection.status != "active" {
        return Err(Error::new(ErrorKind::Conflict, "issuer_not_ready"));
    }
    let kind = connection.kind()?;
    let entry = catalog::entry(kind);
    let known = if connection.currencies.is_empty() {
        entry.currencies.contains(&req.currency)
    } else {
        connection.currencies.iter().any(|c| c == req.currency)
    };
    if !known {
        return Err(Error::field("currency", "unsupported"));
    }
    let id = new_id();
    let until = OffsetDateTime::now_utc() + LIFETIME;
    sqlx::query(
        "INSERT INTO issued_cards (id, tenant_id, user_id, issuer_id, run_id, call_key, merchant, amount, currency, state, close_after)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, 'approval', $10)",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(issuer_id)
    .bind(req.run_id)
    .bind(req.call_key)
    .bind(req.merchant)
    .bind(req.amount)
    .bind(req.currency)
    .bind(until)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    audit(
        &mut tx,
        audit_entry(scope, "issued_card.request", id, json!({ "issuer": kind.as_str(), "merchant": req.merchant, "amount": req.amount, "currency": req.currency })),
    )
    .await?;
    // Recorded before the issuer is asked: a card made while this process stops is still closed.
    tx.commit().await.map_err(db_err)?;
    let wanted = spec(id, req.merchant, req.amount, req.currency, until);
    let mut s = Session::open(db, env, scope, issuer_id).await?;
    let made = s.issuer.create(&wanted).await;
    record(s, env, scope, id, made).await
}

/// Records what the issuer answered: a card (its vault item made), an approval to wait for, or a
/// failure.
async fn record(
    mut s: Session,
    env: &Envelope,
    scope: Scope,
    id: Uuid,
    made: Result<Created, Failure>,
) -> Result<Outcome, Error> {
    let reveals_number = catalog::entry(s.connection.kind()?).capabilities.reveals_number;
    match &made {
        Ok(Created::Card(card)) => {
            sqlx::query("SAVEPOINT keep_card")
                .execute(&mut *s.tx)
                .await
                .map_err(db_err)?;
            if let Err(e) = keep(&mut s, env, scope, id, card, reveals_number).await {
                // A card the vault cannot hold is not left open at the issuer: it is closed now,
                // with the usual retries.
                sqlx::query("ROLLBACK TO SAVEPOINT keep_card")
                    .execute(&mut *s.tx)
                    .await
                    .map_err(db_err)?;
                sqlx::query(
                    "UPDATE issued_cards SET state = 'active', remote_id = $2, last4 = NULLIF($3, ''), error = 'not_kept',
                            approval_token = NULL, close_after = now(), updated_at = now() WHERE id = $1",
                )
                .bind(id)
                .bind(&card.id)
                .bind(&card.last4)
                .execute(&mut *s.tx)
                .await
                .map_err(db_err)?;
                s.finish(env, scope).await?.commit().await.map_err(db_err)?;
                return Err(e);
            }
        }
        Ok(Created::Approval { token }) => {
            sqlx::query("UPDATE issued_cards SET approval_token = $2, updated_at = now() WHERE id = $1")
                .bind(id)
                .bind(token)
                .execute(&mut *s.tx)
                .await
                .map_err(db_err)?;
        }
        Err(f) => {
            sqlx::query("UPDATE issued_cards SET state = 'failed', error = $2, closed_at = now(), updated_at = now() WHERE id = $1")
                .bind(id)
                .bind(f.code())
                .execute(&mut *s.tx)
                .await
                .map_err(db_err)?;
        }
    }
    let mut tx = s.finish(env, scope).await?;
    let card = get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    made.map_err(|f| issuers::failure(&f))?;
    Ok(Outcome { card, reveals_number })
}

/// Keeps a card the issuer made: its vault item, and its record active.
async fn keep(
    s: &mut Session,
    env: &Envelope,
    scope: Scope,
    id: Uuid,
    card: &bragnan_cards::Card,
    reveals_number: bool,
) -> Result<(), Error> {
    let row = get(&mut s.tx, id).await?;
    let workspace_id: Uuid = sqlx::query_scalar(
        "SELECT id FROM workspaces WHERE kind = 'personal' AND created_by = app_user() AND id = ANY (app_workspaces())",
    )
    .fetch_one(&mut *s.tx)
    .await
    .map_err(db_err)?;
    let item = store::create(
        &mut s.tx,
        env,
        scope,
        NewSecret {
            workspace_id,
            kind: SecretKind::Card,
            name: format!("Virtual card for {} ({})", row.merchant, s.connection.label)
                .chars()
                .take(200)
                .collect(),
            metadata: json!({
                "url": format!("https://{}", row.merchant),
                "card": { "brand": "card", "last4": card.last4 },
                "issued": { "issuer": s.connection.kind, "reveals_number": reveals_number },
            }),
            tags: vec!["virtual-card".into()],
            fields: Zeroizing::new(json!({ "issued_card": id }).to_string()),
            expires_at: Some(row.close_after),
            rotate_after: None,
        },
    )
    .await?;
    sqlx::query(
        "UPDATE issued_cards SET state = 'active', remote_id = $2, last4 = NULLIF($3, ''), secret_id = $4,
                approval_token = NULL, error = NULL, updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(&card.id)
    .bind(&card.last4)
    .bind(item.id)
    .execute(&mut *s.tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// Where a card waiting for the person's approval stands: asked again at the issuer, made once
/// they approved. Any other card is given back as it is.
pub async fn resume(db: &Db, env: &Envelope, scope: Scope, id: Uuid) -> Result<Outcome, Error> {
    let mut tx = db.scoped(scope).await?;
    let row: (
        String,
        Option<String>,
        Uuid,
        String,
        i64,
        String,
        OffsetDateTime,
        OffsetDateTime,
    ) = sqlx::query_as(
        "SELECT state, approval_token, issuer_id, merchant, amount, currency, close_after, created_at
         FROM issued_cards WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)?;
    let (state, token, issuer_id, merchant, amount, currency, until, created) = row;
    let card = get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    let Some(token) = token.filter(|_| state == "approval") else {
        let mut tx = db.scoped(scope).await?;
        let kind = issuers::get(&mut tx, issuer_id).await?.kind()?;
        tx.commit().await.map_err(db_err)?;
        return Ok(Outcome {
            card,
            reveals_number: catalog::entry(kind).capabilities.reveals_number,
        });
    };
    let mut s = Session::open(db, env, scope, issuer_id).await?;
    let made = if OffsetDateTime::now_utc() > created + APPROVAL {
        Err(Failure::Denied)
    } else {
        s.issuer
            .resume(&spec(id, &merchant, amount, &currency, until), &token)
            .await
    };
    record(s, env, scope, id, made).await
}

/// The fields of an issued card's vault item, read from its issuer now: its number, code and
/// expiry, with the billing details kept on the connection. `None` when the item is not an issued
/// card. A closed card, or an issuer that never gives numbers to a server, is refused.
pub async fn reveal(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    secret_id: Uuid,
    reason: &str,
) -> Result<Option<Zeroizing<String>>, Error> {
    let row: Option<(Uuid, Uuid, Option<String>, String)> = sqlx::query_as(
        "SELECT id, issuer_id, remote_id, CASE WHEN close_after <= now() THEN 'expired' ELSE state END
               FROM issued_cards WHERE secret_id = $1",
    )
    .bind(secret_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    let Some((id, issuer_id, remote_id, state)) = row else {
        return Ok(None);
    };
    let remote_id = remote_id
        .filter(|_| state == "active")
        .ok_or_else(|| Error::new(ErrorKind::Conflict, "This virtual card is closed."))?;
    let (connection, mut issuer) = issuers::connector(tx, env, scope, issuer_id).await?;
    if !catalog::entry(connection.kind()?).capabilities.reveals_number {
        return Err(Error::new(ErrorKind::Conflict, "card_filled_by_person"));
    }
    let details = issuer.details(&remote_id).await;
    issuers::save(tx, env, scope, &connection, issuer.as_ref()).await?;
    let details = details.map_err(|f| issuers::failure(&f))?;
    let mut fields = serde_json::Map::new();
    for (k, v) in issuers::billing_in(issuer.as_ref()) {
        fields.insert(k, Value::String(v));
    }
    if let Some(h) = &details.holder
        && !fields.contains_key("holder")
    {
        fields.insert("holder".into(), Value::String(h.clone()));
    }
    fields.insert("number".into(), Value::String(details.number.to_string()));
    fields.insert("cvc".into(), Value::String(details.cvc.to_string()));
    fields.insert(
        "expiry".into(),
        Value::String(format!("{:02}/{}", details.exp_month, details.exp_year)),
    );
    drop(details);
    let text = Zeroizing::new(Value::Object(fields).to_string());
    audit(
        tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("secret"),
            target_id: Some(secret_id.to_string()),
            metadata: json!({ "reason": reason, "issued_card": id }),
            ..AuditEntry::new("vault.reveal", "success")
        },
    )
    .await?;
    Ok(Some(text))
}

/// Closes a card at its issuer and removes its vault item. A card the issuer no longer has counts
/// as closed; a failure is recorded and tried again later.
pub async fn close(db: &Db, env: &Envelope, scope: Scope, id: Uuid) -> Result<IssuedCard, Error> {
    let mut tx = db.scoped(scope).await?;
    let card = get(&mut tx, id).await?;
    let remote: Option<String> = sqlx::query_scalar("SELECT remote_id FROM issued_cards WHERE id = $1")
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    if !matches!(card.state.as_str(), "approval" | "active" | "frozen") {
        return Ok(card);
    }
    let mut s = Session::open(db, env, scope, card.issuer_id).await?;
    let closed = match &remote {
        Some(r) => match s.issuer.close(r).await {
            Err(Failure::NotFound) => Ok(()),
            other => other,
        },
        // Never made: nothing to close at the issuer.
        None => Ok(()),
    };
    match &closed {
        Ok(()) => {
            sqlx::query(
                "UPDATE issued_cards SET state = 'closed', closed_at = now(), error = NULL, approval_token = NULL,
                        next_attempt_at = NULL, updated_at = now() WHERE id = $1",
            )
            .bind(id)
            .execute(&mut *s.tx)
            .await
            .map_err(db_err)?;
            if let Some(item) = card.secret_id {
                // The item is the card's own: it goes with it (no other item is removed here).
                sqlx::query("DELETE FROM secrets WHERE id = $1 AND owner_user_id = $2")
                    .bind(item)
                    .bind(scope.user_id)
                    .execute(&mut *s.tx)
                    .await
                    .map_err(db_err)?;
            }
            audit(&mut s.tx, audit_entry(scope, "issued_card.close", id, json!({}))).await?;
        }
        Err(f) => {
            // 1, 2, 4… minutes, at most an hour.
            sqlx::query(
                "UPDATE issued_cards SET error = $2, close_attempts = close_attempts + 1,
                        next_attempt_at = now() + least(interval '1 hour', interval '1 minute' * power(2, close_attempts)),
                        updated_at = now() WHERE id = $1",
            )
            .bind(id)
            .bind(format!("close_{}", f.code()))
            .execute(&mut *s.tx)
            .await
            .map_err(db_err)?;
        }
    }
    let mut tx = s.finish(env, scope).await?;
    let card = get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    closed.map_err(|f| issuers::failure(&f))?;
    Ok(card)
}

/// Cards whose time has come: their run ended a while ago, their hour is over, or their approval
/// was never given. Read by the worker, across tenants.
pub async fn due(db: &Db) -> Result<Vec<(Uuid, Uuid, Uuid)>, Error> {
    sqlx::query_as(
        "SELECT c.tenant_id, c.user_id, c.id FROM issued_cards c
         LEFT JOIN runs r ON r.id = c.run_id
         WHERE c.state IN ('approval', 'active', 'frozen')
           AND c.close_attempts < $1
           AND (c.next_attempt_at IS NULL OR c.next_attempt_at <= now())
           AND (c.close_after <= now()
                OR r.finished_at <= now() - $2::interval
                OR (c.state = 'approval' AND c.created_at <= now() - $3::interval))
         ORDER BY c.close_after LIMIT 200",
    )
    .bind(CLOSE_ATTEMPTS)
    .bind(format!("{} seconds", AFTER_RUN.whole_seconds()))
    .bind(format!("{} seconds", APPROVAL.whole_seconds()))
    .fetch_all(db.system())
    .await
    .map_err(db_err)
}

/// Closes every card whose time has come; one that fails does not stop the others.
pub async fn close_due(db: &Db, env: &Envelope) -> Result<usize, Error> {
    let mut closed = 0;
    for (tenant_id, user_id, id) in due(db).await? {
        match close(db, env, Scope { tenant_id, user_id }, id).await {
            Ok(_) => closed += 1,
            Err(e) => tracing::warn!(card = %id, error = %e.message, "could not close a virtual card"),
        }
    }
    Ok(closed)
}

//! The administrators' connection to the platform: one per instance, its token sealed by the
//! vault, readable by instance administrators only (RLS). Also the last change asked for and how
//! it ends.

use bragnan_core::error::{Error as CoreError, ErrorKind};
use bragnan_core::platform::{Installation, Platform};
use bragnan_core::redact::Secret;
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err};
use bragnan_vault::{Envelope, Sealed};
use serde::Serialize;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::{Deployment, Error, Resource, State, Variable};

pub const PURPOSE: &str = "platform.token";

/// After this, a change nobody saw the end of has failed.
const TIMEOUT: Duration = Duration::minutes(60);
/// The platform says it is done: how long this server may still be the old one.
const HANDOVER: Duration = Duration::minutes(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = PlatformChangeKind)]
pub enum ChangeKind {
    Update,
    Services,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = PlatformChangeState)]
pub enum ChangeState {
    Running,
    Succeeded,
    Failed,
}

/// The last change Bragnan asked the platform for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[schema(as = PlatformChange)]
pub struct Change {
    pub kind: ChangeKind,
    /// The version, or the optional services with commas between them (empty: none).
    pub target: String,
    pub state: ChangeState,
    /// Why it failed, or why its state cannot be read now: a code of the platform connection, or
    /// `deployment_failed` (the platform's own log says why), `not_applied` (the platform
    /// finished, but this server did not change), `timed_out`.
    pub error: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub requested_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub finished_at: Option<OffsetDateTime>,
    #[serde(skip)]
    pub deployment: Option<String>,
}

/// The connection as administrators see it: never its token.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = PlatformConnection)]
pub struct Connection {
    #[serde(skip)]
    pub platform: String,
    pub address: String,
    /// This deployment on the platform, and the name it has there.
    pub resource_id: String,
    pub resource_name: String,
    /// The token's last characters.
    pub token_hint: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub last_test_at: Option<OffsetDateTime>,
    /// Why the last test failed; absent when it went well.
    pub last_test_error: Option<String>,
    #[serde(skip)]
    pub change: Option<Change>,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    tenant_id: Uuid,
    platform: String,
    address: String,
    resource_id: String,
    resource_name: String,
    key_version: i32,
    wrapped_dek: Vec<u8>,
    ciphertext: Vec<u8>,
    token_hint: Option<String>,
    last_test_at: Option<OffsetDateTime>,
    last_test_error: Option<String>,
    change_kind: Option<String>,
    change_target: Option<String>,
    change_state: Option<String>,
    change_error: Option<String>,
    change_deployment: Option<String>,
    change_requested_at: Option<OffsetDateTime>,
    change_finished_at: Option<OffsetDateTime>,
}

impl Row {
    fn connection(&self) -> Connection {
        let change = self.change_requested_at.map(|requested_at| Change {
            kind: match self.change_kind.as_deref() {
                Some("services") => ChangeKind::Services,
                _ => ChangeKind::Update,
            },
            target: self.change_target.clone().unwrap_or_default(),
            state: match self.change_state.as_deref() {
                Some("running") => ChangeState::Running,
                Some("succeeded") => ChangeState::Succeeded,
                _ => ChangeState::Failed,
            },
            error: self.change_error.clone(),
            requested_at,
            finished_at: self.change_finished_at,
            deployment: self.change_deployment.clone(),
        });
        Connection {
            platform: self.platform.clone(),
            address: self.address.clone(),
            resource_id: self.resource_id.clone(),
            resource_name: self.resource_name.clone(),
            token_hint: self.token_hint.clone(),
            last_test_at: self.last_test_at,
            last_test_error: self.last_test_error.clone(),
            change,
        }
    }
}

async fn row(tx: &mut Tx) -> Result<Option<Row>, CoreError> {
    sqlx::query_as("SELECT * FROM platform_connections")
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)
}

pub async fn read(tx: &mut Tx) -> Result<Option<Connection>, CoreError> {
    Ok(row(tx).await?.map(|r| r.connection()))
}

/// The connection with its token, to call the platform.
pub async fn open(tx: &mut Tx, env: &Envelope) -> Result<Option<(Connection, Secret<String>)>, CoreError> {
    let Some(r) = row(tx).await? else {
        return Ok(None);
    };
    let plain = env.open(
        r.tenant_id,
        r.id,
        PURPOSE,
        &Sealed {
            key_version: r.key_version as u32,
            wrapped_dek: r.wrapped_dek.clone(),
            ciphertext: r.ciphertext.clone(),
        },
    )?;
    let token = String::from_utf8(plain.to_vec())
        .map_err(|_| CoreError::new(ErrorKind::Internal, "the platform token is unreadable"))?;
    Ok(Some((r.connection(), Secret::new(token))))
}

/// A token as people paste it, or `None` when it cannot be one.
pub fn clean_token(raw: &str) -> Option<String> {
    let t = raw.trim();
    ((8..=512).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_graphic())).then(|| t.to_owned())
}

async fn note(
    tx: &mut Tx,
    scope: Scope,
    action: &str,
    outcome: &str,
    metadata: serde_json::Value,
) -> Result<(), CoreError> {
    audit(
        tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("instance"),
            metadata,
            ..AuditEntry::new(action, outcome)
        },
    )
    .await
}

/// Saves a connection that was just tested. It replaces the one there was.
pub async fn save(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    platform: Platform,
    address: &str,
    token: &Secret<String>,
    resource: &Resource,
) -> Result<Connection, CoreError> {
    let id = Uuid::now_v7();
    let sealed = env.seal(scope.tenant_id, id, PURPOSE, token.expose().as_bytes())?;
    // A short token's end would say too much of it.
    let hint = (token.expose().len() >= 20).then(|| token.expose()[token.expose().len() - 4..].to_owned());
    let name: String = resource.name.chars().take(200).collect();
    sqlx::query("DELETE FROM platform_connections")
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    sqlx::query(
        "INSERT INTO platform_connections (id, tenant_id, platform, address, resource_id, resource_name,
                                           key_version, wrapped_dek, ciphertext, token_hint, last_test_at, created_by)
         VALUES ($1, app_tenant(), $2, $3, $4, $5, $6, $7, $8, $9, now(), app_user())",
    )
    .bind(id)
    .bind(platform.as_str())
    .bind(address)
    .bind(&resource.id)
    .bind(if name.is_empty() { &resource.id } else { &name })
    .bind(sealed.key_version as i32)
    .bind(&sealed.wrapped_dek)
    .bind(&sealed.ciphertext)
    .bind(hint)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    note(
        tx,
        scope,
        "admin.platform.connect",
        "success",
        serde_json::json!({ "platform": platform.as_str(), "address": address, "resource_id": resource.id }),
    )
    .await?;
    read(tx).await?.ok_or_else(CoreError::not_found)
}

pub async fn delete(tx: &mut Tx, scope: Scope) -> Result<(), CoreError> {
    let deleted = sqlx::query("DELETE FROM platform_connections")
        .execute(&mut **tx)
        .await
        .map_err(db_err)?
        .rows_affected();
    if deleted > 0 {
        note(
            tx,
            scope,
            "admin.platform.disconnect",
            "success",
            serde_json::json!({}),
        )
        .await?;
    }
    Ok(())
}

pub async fn record_test(tx: &mut Tx, outcome: Result<(), Error>) -> Result<(), CoreError> {
    sqlx::query(
        "UPDATE platform_connections SET last_test_at = now(), last_test_error = $1, updated_at = now()",
    )
    .bind(outcome.err().map(Error::code))
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// Why a change did not leave.
#[derive(Debug)]
pub enum ChangeError {
    NotConnected,
    /// Another change is in progress on the platform.
    Running,
    /// The platform did not accept it; the variable is back to what it was.
    Refused(Error),
    Failed(CoreError),
}

impl From<CoreError> for ChangeError {
    fn from(e: CoreError) -> Self {
        Self::Failed(e)
    }
}

/// Writes one variable on the platform and deploys. When the deployment is refused, the variable
/// goes back to what runs now, so that a later deployment by hand changes nothing by surprise.
pub async fn change(
    db: &Db,
    env: &Envelope,
    scope: Scope,
    installation: &Installation,
    variable: Variable,
    before: Variable,
) -> Result<(), ChangeError> {
    let mut tx = db.scoped(scope).await?;
    let (c, token) = open(&mut tx, env)
        .await?
        .filter(|(c, _)| c.platform == installation.platform.as_str())
        .ok_or(ChangeError::NotConnected)?;
    let started = begin(&mut tx, scope, &variable).await?;
    tx.commit().await.map_err(db_err)?;
    if !started {
        return Err(ChangeError::Running);
    }
    tracing::warn!(platform = installation.platform.as_str(), name = variable.name(),
        value = %variable.value(), "change asked through the platform");
    let outcome = async {
        let client = crate::connect(installation.platform, &c.address, token, &c.resource_id)?;
        client.set(vec![variable]).await?;
        match client.deploy().await {
            Ok(d) => Ok(d),
            Err(e) => {
                if let Err(undo) = client.set(vec![before]).await {
                    tracing::warn!(error = undo.code(), "the platform kept the refused change");
                }
                Err(e)
            }
        }
    }
    .await;
    let mut tx = db.scoped(scope).await?;
    requested(&mut tx, scope, &outcome).await?;
    tx.commit().await.map_err(db_err)?;
    outcome.map(|_| ()).map_err(ChangeError::Refused)
}

/// Starts a change; `false` when one is already running.
pub async fn begin(tx: &mut Tx, scope: Scope, variable: &Variable) -> Result<bool, CoreError> {
    let (kind, target) = match variable {
        Variable::Version(_) => ("update", variable.value()),
        Variable::Services(_) => ("services", variable.value()),
    };
    let started = sqlx::query(
        "UPDATE platform_connections
            SET change_kind = $1, change_target = $2, change_state = 'running', change_error = NULL,
                change_deployment = NULL, change_requested_at = now(), change_finished_at = NULL, updated_at = now()
          WHERE change_state IS DISTINCT FROM 'running' OR change_requested_at < now() - make_interval(mins => $3)",
    )
    .bind(kind)
    .bind(&target)
    .bind(TIMEOUT.whole_minutes() as i32)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?
    .rows_affected()
        > 0;
    if started {
        note(
            tx,
            scope,
            if kind == "update" {
                "admin.platform.update"
            } else {
                "admin.platform.services"
            },
            "success",
            serde_json::json!({ "target": target }),
        )
        .await?;
    }
    Ok(started)
}

/// Records what the platform answered to the change that [`begin`] started.
pub async fn requested(
    tx: &mut Tx,
    scope: Scope,
    outcome: &Result<Deployment, Error>,
) -> Result<(), CoreError> {
    match outcome {
        Ok(d) => {
            sqlx::query(
                "UPDATE platform_connections SET change_deployment = $1, updated_at = now() WHERE change_state = 'running'",
            )
            .bind(&d.id)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
            Ok(())
        }
        Err(e) => {
            finish(tx, ChangeState::Failed, Some(e.code())).await?;
            note(
                tx,
                scope,
                "admin.platform.change_refused",
                "failure",
                serde_json::json!({ "error": e.code() }),
            )
            .await
        }
    }
}

pub async fn finish(tx: &mut Tx, state: ChangeState, error: Option<&str>) -> Result<(), CoreError> {
    let state = match state {
        ChangeState::Running => return Ok(()),
        ChangeState::Succeeded => "succeeded",
        ChangeState::Failed => "failed",
    };
    sqlx::query(
        "UPDATE platform_connections
            SET change_state = $1, change_error = $2, change_finished_at = now(), updated_at = now()
          WHERE change_state = 'running'",
    )
    .bind(state)
    .bind(error)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

impl Change {
    /// This server is already what the change asked for: nothing proves it better.
    pub fn reached(&self, installation: &Installation, current_version: &str) -> bool {
        match self.kind {
            ChangeKind::Update => self.target == current_version,
            ChangeKind::Services => {
                self.target == Variable::Services(installation.services().into_iter().collect()).value()
            }
        }
    }

    /// Where the change stands, from what this server is and what the platform says, with an error
    /// code when it failed or when the platform could not be asked.
    pub fn settle(
        &self,
        reached: bool,
        platform: Result<State, Error>,
        now: OffsetDateTime,
    ) -> (ChangeState, Option<&'static str>) {
        if self.state != ChangeState::Running {
            return (self.state, None);
        }
        if reached {
            return (ChangeState::Succeeded, None);
        }
        let age = now - self.requested_at;
        match platform {
            Ok(State::Failed) => (ChangeState::Failed, Some("deployment_failed")),
            Ok(State::Succeeded) if age > HANDOVER => (ChangeState::Failed, Some("not_applied")),
            _ if age > TIMEOUT => (ChangeState::Failed, Some("timed_out")),
            Ok(_) => (ChangeState::Running, None),
            Err(e) => (ChangeState::Running, Some(e.code())),
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn change(kind: ChangeKind, target: &str) -> Change {
        Change {
            kind,
            target: target.into(),
            state: ChangeState::Running,
            error: None,
            requested_at: OffsetDateTime::UNIX_EPOCH,
            finished_at: None,
            deployment: None,
        }
    }

    #[test]
    fn a_change_succeeds_only_when_this_server_changed() {
        let c = change(ChangeKind::Update, "0.3.0");
        let at = |m: i64| OffsetDateTime::UNIX_EPOCH + Duration::minutes(m);
        assert_eq!(
            c.settle(false, Ok(State::Succeeded), at(1)),
            (ChangeState::Running, None)
        );
        assert_eq!(
            c.settle(false, Ok(State::Succeeded), at(6)),
            (ChangeState::Failed, Some("not_applied"))
        );
        assert_eq!(
            c.settle(true, Err(Error::Unreachable), at(1)),
            (ChangeState::Succeeded, None)
        );
        assert_eq!(
            c.settle(false, Ok(State::Failed), at(1)),
            (ChangeState::Failed, Some("deployment_failed"))
        );
        assert_eq!(
            c.settle(false, Err(Error::Unreachable), at(2)),
            (ChangeState::Running, Some("unreachable"))
        );
        assert_eq!(
            c.settle(false, Ok(State::Running), at(61)),
            (ChangeState::Failed, Some("timed_out"))
        );
    }

    #[test]
    fn what_this_server_is_comes_from_its_environment() {
        let i = crate::detect(|k| match k {
            "BRAGNAN_PLATFORM" => Some("dokploy".into()),
            "BRAGNAN_VERSION" => Some("0.2.0".into()),
            "BRAGNAN_PLATFORM_SERVICES" => Some("voice,antivirus".into()),
            _ => None,
        })
        .unwrap();
        assert!(change(ChangeKind::Update, "0.2.0").reached(&i, "0.2.0"));
        assert!(!change(ChangeKind::Update, "0.3.0").reached(&i, "0.2.0"));
        assert!(change(ChangeKind::Services, "antivirus,voice").reached(&i, "0.2.0"));
        assert!(!change(ChangeKind::Services, "").reached(&i, "0.2.0"));
    }

    #[test]
    fn a_token_is_one_printable_word() {
        assert_eq!(clean_token(" 3|abcdefgh \n").as_deref(), Some("3|abcdefgh"));
        assert_eq!(clean_token("short"), None);
        assert_eq!(clean_token("two words here"), None);
        assert_eq!(clean_token("abcdefgh\r\nx-evil: 1"), None);
    }
}

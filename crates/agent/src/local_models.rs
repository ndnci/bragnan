//! Models that run on this server (ADR-0087): what an administrator installs, follows, sets and
//! removes, and the shared provider **This server** they make up.
//!
//! The service that runs them (LocalAI) knows what is installed and how far a download is; it is
//! asked each time. Here are the requests waiting for it, one download at a time, because it
//! forgets its own when it restarts. The API moves them along when somebody looks, the worker the
//! rest of the time ([`follow`]): whoever holds the lock does it.

use std::time::Duration;

use bragnan_core::config::Config;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::ids::new_id;
use bragnan_db::{AuditEntry, Db, Tx, audit, db_err, sqlx};
use bragnan_local_models::catalog::{self, Use};
use bragnan_local_models::client::{LocalAi, LocalAiError, Progress, hub_address};
use bragnan_local_models::machine::{Assessment, Machine, Needs, Rating};
use bragnan_local_models::settings::{ModelSettings, ServiceSettings};
use bragnan_providers::{ModelInfo, ModelUse, ProviderKind};
use bragnan_vault::Envelope;
use serde::Serialize;
use serde_json::Value;
use tokio_util::sync::CancellationToken;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::providers;

/// Times a download is started again after the service forgot it.
const MAX_TRIES: i16 = 5;
/// While something is being installed, and when nothing is.
const FOLLOW_EVERY: Duration = Duration::from_secs(5);
const REST: Duration = Duration::from_secs(300);
/// How long removing a model may take before the screen is answered.
const REMOVAL: Duration = Duration::from_secs(30);

#[derive(Clone)]
pub struct LocalModels {
    client: LocalAi,
    memory_mb: Option<u64>,
    envelope: Envelope,
}

/// A model asked for and not installed yet.
#[derive(Debug, Clone, Serialize, ToSchema)]
#[schema(as = LocalModelInstall)]
pub struct Install {
    pub name: String,
    /// On Hugging Face, for a model added by its address.
    pub address: Option<String>,
    /// `waiting`, `downloading` or `failed`.
    pub state: String,
    /// While it downloads.
    pub percent: Option<u8>,
    /// Bytes of the file being downloaded, when the service says them.
    pub received: Option<u64>,
    pub total: Option<u64>,
    /// Why it failed: `stopped` (the service restarted too many times), the code of a reason this
    /// server cannot run it (`disk_low`, `memory_low`, `gpu_needed`), or what the service said.
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
#[schema(as = InstalledLocalModel)]
pub struct InstalledModel {
    pub name: String,
    pub uses: Vec<Use>,
    /// Its size on the disk, in bytes.
    pub size: u64,
    pub assessment: Assessment,
    /// How much of a conversation it reads at once, in tokens.
    pub context: Option<u64>,
}

/// What the service has and what it is doing.
#[derive(Debug, Clone, Serialize, ToSchema)]
#[schema(as = LocalModelsStatus)]
pub struct Status {
    pub machine: Machine,
    pub installed: Vec<InstalledModel>,
    pub installing: Vec<Install>,
    pub settings: ServiceSettings,
}

/// Where a model is used, as counts of people and spaces.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, ToSchema, sqlx::FromRow)]
#[schema(as = LocalModelPlaces)]
pub struct Places {
    /// Profiles that name it.
    pub profiles: i64,
    /// Lists of models that create something.
    pub creations: i64,
    /// People whose voice goes through it.
    pub voices: i64,
    /// People who chose it for their messages.
    pub choices: i64,
    /// Memory search reads with it: it cannot be removed.
    pub memory_search: bool,
}

impl Places {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// What came of asking to remove a model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Removal {
    Removed,
    /// It is used there: nothing was removed.
    Used(Places),
}

/// What a model of the service can do for Bragnan.
pub fn model_use(u: Use) -> ModelUse {
    match u {
        Use::Chat | Use::Code | Use::Vision => ModelUse::Chat,
        Use::Embedding => ModelUse::Embedding,
        Use::Transcription => ModelUse::Transcription,
        Use::Speech => ModelUse::Speech,
        Use::Image => ModelUse::Image,
        Use::Video => ModelUse::Video,
        Use::Music => ModelUse::Music,
        Use::Sound => ModelUse::Sound,
    }
}

/// What an installed model is for: as the catalog says it, else from what the service says it can do.
fn uses(name: &str, abilities: &[String]) -> Vec<Use> {
    if let Some(m) = catalog::model(name) {
        return m.uses.clone();
    }
    let lower = name.to_lowercase();
    let music = ["music", "song", "ace-step", "yue"]
        .iter()
        .any(|w| lower.contains(w));
    // One that reads for a search is said to chat as well: it does not.
    let reads = abilities.iter().any(|a| a == "embeddings");
    let mut out = Vec::new();
    for a in abilities {
        let u = match a.as_str() {
            "chat" | "completion" if !reads => Use::Chat,
            "vision" => Use::Vision,
            "embeddings" => Use::Embedding,
            "transcript" => Use::Transcription,
            "tts" => Use::Speech,
            "image" => Use::Image,
            "video" => Use::Video,
            "sound_generation" if music => Use::Music,
            "sound_generation" => Use::Sound,
            _ => continue,
        };
        if !out.contains(&u) {
            out.push(u);
        }
    }
    out
}

fn service_error(e: LocalAiError) -> Error {
    match e {
        LocalAiError::NotFound => Error::not_found(),
        LocalAiError::Refused(said) => Error::new(ErrorKind::Conflict, said),
        LocalAiError::Unreachable | LocalAiError::Token => Error::new(
            ErrorKind::Unavailable,
            "The service that runs the models of this server does not answer.",
        ),
    }
}

/// Why it cannot run here, as the code of the first reason that says so.
fn refusal(a: &Assessment) -> Option<&str> {
    const BLOCKING: [&str; 3] = ["gpu_needed", "memory_low", "disk_low"];
    (a.rating == Rating::CannotRun)
        .then(|| {
            a.reasons
                .iter()
                .map(|r| r.code.as_str())
                .find(|c| BLOCKING.contains(c))
        })
        .flatten()
}

async fn lock(tx: &mut Tx) -> Result<(), Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('bragnan.local_models', 0))")
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// `None` when somebody else is doing it already.
async fn try_lock(tx: &mut Tx) -> Result<Option<()>, Error> {
    let got: bool =
        sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(hashtextextended('bragnan.local_models', 0))")
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?;
    Ok(got.then_some(()))
}

async fn failed(tx: &mut Tx, name: &str, why: &str) -> Result<(), Error> {
    let why: String = why.chars().take(500).collect();
    tracing::warn!(model = %name, error = %why, "a local model was not installed");
    sqlx::query(
        "UPDATE local_model_installs SET state = 'failed', job = NULL, error = $2, updated_at = now()
         WHERE name = $1",
    )
    .bind(name)
    .bind(why)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

async fn forget(tx: &mut Tx, name: &str) -> Result<bool, Error> {
    let n = sqlx::query("DELETE FROM local_model_installs WHERE name = $1")
        .bind(name)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?
        .rows_affected();
    Ok(n > 0)
}

impl LocalModels {
    pub fn from_config(cfg: &Config, envelope: Envelope) -> Option<Self> {
        let c = cfg.local_models.as_ref()?;
        let Some(client) = LocalAi::new(&c.url, c.token.clone()) else {
            tracing::error!("BRAGNAN_LOCAL_MODELS_URL is not a valid URL; local models are off");
            return None;
        };
        Some(Self {
            client,
            memory_mb: c.memory_mb,
            envelope,
        })
    }

    pub async fn machine(&self) -> Result<Machine, Error> {
        self.client.machine(self.memory_mb).await.map_err(service_error)
    }

    /// What is installed and what is being installed. Moves the installs along first: what the
    /// screen shows is what is so.
    pub async fn status(&self, db: &Db) -> Result<Status, Error> {
        self.advance(db).await?;
        let machine = self.machine().await?;
        let abilities = self.client.abilities().await.map_err(service_error)?;
        let installed = self
            .client
            .installed()
            .await
            .map_err(service_error)?
            .into_iter()
            .map(|m| {
                let known = abilities.iter().find(|a| a.id == m.name);
                let uses = uses(&m.name, known.map_or(&[], |a| &a.can));
                let needs = catalog::model(&m.name).map_or_else(
                    || Needs::of(&uses, m.size, false, false),
                    catalog::CatalogModel::needs,
                );
                InstalledModel {
                    assessment: machine.assess(&needs, true),
                    context: known.and_then(|a| a.context),
                    size: m.size,
                    name: m.name,
                    uses,
                }
            })
            .collect();
        Ok(Status {
            machine,
            installed,
            installing: self.installs(db).await?,
            settings: self.client.service_settings().await.map_err(service_error)?,
        })
    }

    async fn installs(&self, db: &Db) -> Result<Vec<Install>, Error> {
        type Row = (String, Option<String>, String, Option<Uuid>, Option<String>);
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT name, address, state, job, error FROM local_model_installs ORDER BY created_at, name",
        )
        .fetch_all(db.system())
        .await
        .map_err(db_err)?;
        let mut out = Vec::with_capacity(rows.len());
        for (name, address, state, job, error) in rows {
            let mut i = Install {
                name,
                address,
                state,
                percent: None,
                received: None,
                total: None,
                error,
            };
            if let Some(job) = job
                && let Ok(Progress::Working {
                    percent,
                    received,
                    total,
                }) = self.client.progress(job).await
            {
                i.percent = Some(percent);
                if total > 0 {
                    (i.received, i.total) = (Some(received.min(total)), Some(total));
                }
            }
            out.push(i);
        }
        Ok(out)
    }

    // ── Installing ──────────────────────────────────────────────────────────

    /// Asks for a model of the catalog. Refused when this server cannot run it, whatever the
    /// screen showed. Asking again while it downloads changes nothing; after a failure it starts
    /// again. Returns whether this call asked for it.
    pub async fn request(&self, db: &Db, name: &str) -> Result<bool, Error> {
        let model = catalog::model(name).ok_or_else(Error::not_found)?;
        if self
            .client
            .installed()
            .await
            .map_err(service_error)?
            .iter()
            .any(|m| m.name == name)
        {
            return Ok(false);
        }
        if let Some(why) = refusal(&self.machine().await?.assess(&model.needs(), false)) {
            return Err(Error::field("model", why));
        }
        self.ask(db, name, None).await
    }

    /// Asks for a model by its address on Hugging Face, whose size nobody knows before.
    pub async fn request_address(&self, db: &Db, address: &str) -> Result<String, Error> {
        let address = hub_address(address).ok_or_else(|| Error::field("address", "invalid"))?;
        let last = address.rsplit('/').next().unwrap_or_default();
        let name: String = last
            .strip_suffix(".gguf")
            .unwrap_or(last)
            .chars()
            .take(150)
            .collect();
        self.ask(db, &name, Some(&address)).await?;
        Ok(name)
    }

    async fn ask(&self, db: &Db, name: &str, address: Option<&str>) -> Result<bool, Error> {
        let mut tx = db.system().begin().await.map_err(db_err)?;
        lock(&mut tx).await?;
        let asked = sqlx::query(
            "INSERT INTO local_model_installs (name, address) VALUES ($1, $2)
             ON CONFLICT (name) DO UPDATE
                SET address = excluded.address, state = 'waiting', error = NULL, tries = 0,
                    created_at = now(), updated_at = now()
              WHERE local_model_installs.state = 'failed'",
        )
        .bind(name)
        .bind(address)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?
        .rows_affected()
            > 0;
        tx.commit().await.map_err(db_err)?;
        self.advance(db).await?;
        Ok(asked)
    }

    /// Stops an installation, or puts a failed one away. Returns whether there was one.
    pub async fn cancel(&self, db: &Db, name: &str) -> Result<bool, Error> {
        let mut tx = db.system().begin().await.map_err(db_err)?;
        lock(&mut tx).await?;
        let job: Option<Uuid> =
            sqlx::query_scalar::<_, Option<Uuid>>("SELECT job FROM local_model_installs WHERE name = $1")
                .bind(name)
                .fetch_optional(&mut *tx)
                .await
                .map_err(db_err)?
                .flatten();
        if let Some(job) = job {
            match self.client.cancel(job).await {
                Ok(()) | Err(LocalAiError::NotFound) => {}
                // Too late to stop, or a kind of download that cannot be: it says so.
                Err(e) => return Err(service_error(e)),
            }
        }
        let was = forget(&mut tx, name).await?;
        tx.commit().await.map_err(db_err)?;
        self.advance(db).await?;
        Ok(was)
    }

    /// A model that answers gets the context this server can hold. Failing to is no reason to say
    /// that it is not installed: it stays a setting of the model.
    async fn fit(&self, name: &str) {
        let done = async {
            let all = self.client.abilities().await?;
            let known = all.iter().find(|a| a.id == name);
            if uses(name, known.map_or(&[], |a| &a.can)).contains(&Use::Chat) {
                self.client.fit_context(name).await?;
            }
            Ok::<_, LocalAiError>(())
        };
        if let Err(e) = done.await {
            tracing::warn!(model = %name, error = %e, "the context of the new model was left as it came");
        }
    }

    /// Looks at the download in progress, then starts the next one. Returns whether something is
    /// left to do.
    pub async fn advance(&self, db: &Db) -> Result<bool, Error> {
        let mut tx = db.system().begin().await.map_err(db_err)?;
        if try_lock(&mut tx).await?.is_none() {
            return Ok(true);
        }
        let mut installed = false;
        let current: Option<(String, Uuid, i16)> =
            sqlx::query_as("SELECT name, job, tries FROM local_model_installs WHERE state = 'downloading'")
                .fetch_optional(&mut *tx)
                .await
                .map_err(db_err)?;
        if let Some((name, job, tries)) = current {
            match self.client.progress(job).await {
                Ok(Progress::Working { .. }) => return Ok(true),
                Ok(Progress::Done) => {
                    tracing::info!(model = %name, "local model installed");
                    self.fit(&name).await;
                    forget(&mut tx, &name).await?;
                    installed = true;
                }
                Ok(Progress::Cancelled) => {
                    forget(&mut tx, &name).await?;
                }
                Ok(Progress::Failed(why)) => failed(&mut tx, &name, &why).await?,
                // The service restarted: it goes on from the files it has.
                Err(LocalAiError::NotFound) if tries < MAX_TRIES => {
                    sqlx::query(
                        "UPDATE local_model_installs SET state = 'waiting', job = NULL, updated_at = now()
                         WHERE name = $1",
                    )
                    .bind(&name)
                    .execute(&mut *tx)
                    .await
                    .map_err(db_err)?;
                }
                Err(LocalAiError::NotFound) => failed(&mut tx, &name, "stopped").await?,
                Err(_) => return Ok(true),
            }
        }
        let pending = self.start_next(&mut tx).await?;
        tx.commit().await.map_err(db_err)?;
        if installed {
            self.sync(db).await?;
        }
        Ok(pending)
    }

    async fn start_next(&self, tx: &mut Tx) -> Result<bool, Error> {
        loop {
            let next: Option<(String, Option<String>)> = sqlx::query_as(
                "SELECT name, address FROM local_model_installs WHERE state = 'waiting'
                 ORDER BY created_at, name LIMIT 1",
            )
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?;
            let Some((name, address)) = next else {
                return Ok(false);
            };
            // The disk may have filled up since it was asked for.
            if let Some(m) = catalog::model(&name).filter(|_| address.is_none()) {
                let Ok(machine) = self.client.machine(self.memory_mb).await else {
                    return Ok(true);
                };
                if let Some(why) = refusal(&machine.assess(&m.needs(), false)) {
                    failed(tx, &name, why).await?;
                    continue;
                }
            }
            let started = match &address {
                Some(a) => self.client.import(a).await,
                None => self.client.install(&name).await,
            };
            match started {
                Ok(job) => {
                    sqlx::query(
                        "UPDATE local_model_installs SET state = 'downloading', job = $2, tries = tries + 1,
                                updated_at = now() WHERE name = $1",
                    )
                    .bind(&name)
                    .bind(job)
                    .execute(&mut **tx)
                    .await
                    .map_err(db_err)?;
                    return Ok(true);
                }
                Err(LocalAiError::Unreachable | LocalAiError::Token) => return Ok(true),
                Err(e) => failed(tx, &name, &e.to_string()).await?,
            }
        }
    }

    // ── Removing ────────────────────────────────────────────────────────────

    /// Removes a model, unless it is used somewhere: the places are said first. With `force`, the
    /// people and the spaces that named it go on with their next model; memory search, which would
    /// have nothing to read with, always keeps its own.
    pub async fn remove(&self, db: &Db, name: &str, force: bool) -> Result<Removal, Error> {
        let mut tx = db.system().begin().await.map_err(db_err)?;
        lock(&mut tx).await?;
        let used = places(&mut tx, name).await?;
        if used.memory_search || (!used.is_empty() && !force) {
            return Ok(Removal::Used(used));
        }
        let job = self.client.remove(name).await.map_err(service_error)?;
        let deadline = tokio::time::Instant::now() + REMOVAL;
        loop {
            match self.client.progress(job).await {
                Ok(Progress::Failed(why)) => return Err(Error::new(ErrorKind::Conflict, why)),
                Ok(Progress::Working { .. }) if tokio::time::Instant::now() < deadline => {
                    tokio::time::sleep(Duration::from_millis(300)).await;
                }
                _ => break,
            }
        }
        for sql in [
            "DELETE FROM model_routes r USING model_providers p
              WHERE p.id = r.provider_id AND p.kind = 'local_models' AND r.model = $1",
            "DELETE FROM media_routes r USING model_providers p
              WHERE p.id = r.provider_id AND p.kind = 'local_models' AND r.model = $1",
            "DELETE FROM model_choices c USING model_providers p
              WHERE p.id = c.provider_id AND p.kind = 'local_models' AND c.model = $1",
            "UPDATE voice_settings v SET mode = 'system', as_instance = true, provider_id = NULL, stt_model = NULL
               FROM model_providers p
              WHERE p.id = v.provider_id AND p.kind = 'local_models' AND v.stt_model = $1",
            "UPDATE voice_settings v SET speak_mode = 'system', speak_provider_id = NULL, tts_model = NULL
               FROM model_providers p
              WHERE p.id = v.speak_provider_id AND p.kind = 'local_models' AND v.tts_model = $1",
        ] {
            sqlx::query(sql)
                .bind(name)
                .execute(&mut *tx)
                .await
                .map_err(db_err)?;
        }
        tx.commit().await.map_err(db_err)?;
        tracing::info!(model = %name, "local model removed");
        self.sync(db).await?;
        Ok(Removal::Removed)
    }

    // ── Settings ────────────────────────────────────────────────────────────

    pub async fn model_settings(&self, name: &str) -> Result<ModelSettings, Error> {
        self.client.model_settings(name).await.map_err(service_error)
    }

    pub async fn set_model_settings(&self, db: &Db, name: &str, s: &ModelSettings) -> Result<(), Error> {
        s.check().map_err(|f| Error::field(f, "out_of_range"))?;
        self.client
            .set_model_settings(name, s)
            .await
            .map_err(service_error)?;
        self.sync(db).await
    }

    pub async fn set_service_settings(&self, s: &ServiceSettings) -> Result<(), Error> {
        s.check().map_err(|f| Error::field(f, "out_of_range"))?;
        self.client.set_service_settings(s).await.map_err(service_error)
    }

    // ── The provider ────────────────────────────────────────────────────────

    /// Brings the provider **This server** in line with what is installed, for each tenant that
    /// has an administrator.
    pub async fn sync(&self, db: &Db) -> Result<(), Error> {
        let sizes = self.client.installed().await.map_err(service_error)?;
        let abilities = self.client.abilities().await.map_err(service_error)?;
        let models: Vec<ModelInfo> = sizes
            .into_iter()
            .filter_map(|m| {
                let known = abilities.iter().find(|a| a.id == m.name);
                let mut wanted: Vec<ModelUse> = Vec::new();
                let does = uses(&m.name, known.map_or(&[], |a| &a.can));
                let sees = known.map(|_| does.contains(&Use::Vision));
                for u in does {
                    let u = model_use(u);
                    if !wanted.contains(&u) {
                        wanted.push(u);
                    }
                }
                (!wanted.is_empty()).then(|| ModelInfo {
                    id: m.name,
                    display_name: None,
                    context_window: known.and_then(|a| a.context),
                    uses: wanted,
                    sees,
                    ..ModelInfo::default()
                })
            })
            .collect();
        let chats: Vec<&str> = models
            .iter()
            .filter(|m| m.uses.contains(&ModelUse::Chat))
            .map(|m| m.id.as_str())
            .collect();
        let listed = serde_json::to_value(&models).map_err(Error::internal)?;
        let base = self.client.api_base();
        let token = self.client.token().expose();

        let mut tx = db.system().begin().await.map_err(db_err)?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('bragnan.local_models_provider', 0))")
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        let admins: Vec<(Uuid, Uuid)> = sqlx::query_as(
            "SELECT DISTINCT ON (tenant_id) tenant_id, id FROM users_who_can('models') ORDER BY tenant_id, created_at, id",
        )
        .fetch_all(&mut *tx)
        .await
        .map_err(db_err)?;
        for (tenant, admin) in admins {
            let current: Option<(Uuid, Option<String>)> = sqlx::query_as(
                "SELECT id, default_model FROM model_providers
                  WHERE tenant_id = $1 AND kind = 'local_models' FOR UPDATE",
            )
            .bind(tenant)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?;
            if current.is_none() && models.is_empty() {
                continue;
            }
            // The one an administrator chose, as long as it is there.
            let default = current
                .as_ref()
                .and_then(|(_, m)| m.as_deref())
                .filter(|m| chats.contains(m))
                .or_else(|| chats.first().copied())
                .map(str::to_owned);
            let (id, new) = current.map_or_else(|| (new_id(), true), |(id, _)| (id, false));
            let sealed = if !new && providers::key_is(&mut tx, &self.envelope, tenant, id, token).await? {
                None
            } else {
                Some(
                    self.envelope
                        .seal(tenant, id, providers::KEY_PURPOSE, token.as_bytes())?,
                )
            };
            if new {
                sqlx::query(
                    "INSERT INTO model_providers (id, tenant_id, owner_user_id, kind, label, allow_private, created_by)
                     VALUES ($1, $2, NULL, $3, $4, true, $5)",
                )
                .bind(id)
                .bind(tenant)
                .bind(ProviderKind::LocalModels.as_str())
                .bind(ProviderKind::LocalModels.label())
                .bind(admin)
                .execute(&mut *tx)
                .await
                .map_err(db_err)?;
            }
            sqlx::query(
                "UPDATE model_providers SET
                    base_url = $2, default_model = $3, models = $4, models_fetched_at = now(),
                    enabled = $5, is_default = is_default AND $3 IS NOT NULL,
                    key_version = coalesce($6, key_version), wrapped_dek = coalesce($7, wrapped_dek),
                    ciphertext = coalesce($8, ciphertext), updated_at = now()
                 WHERE id = $1",
            )
            .bind(id)
            .bind(&base)
            .bind(default)
            .bind(&listed)
            .bind(!models.is_empty())
            .bind(sealed.as_ref().map(|s| s.key_version as i32))
            .bind(sealed.as_ref().map(|s| s.wrapped_dek.clone()))
            .bind(sealed.as_ref().map(|s| s.ciphertext.clone()))
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
            if new {
                audit(
                    &mut tx,
                    AuditEntry {
                        tenant_id: Some(tenant),
                        target_type: Some("model_provider"),
                        target_id: Some(id.to_string()),
                        ..AuditEntry::new("provider.local_models.create", "success")
                    },
                )
                .await?;
            }
        }
        tx.commit().await.map_err(db_err)
    }
}

/// The part is not installed any more: its provider is put aside, with everybody's choices, for
/// the day it comes back.
pub async fn put_aside(db: &Db) -> Result<(), Error> {
    sqlx::query(
        "UPDATE model_providers SET enabled = false, is_default = false, updated_at = now()
          WHERE kind = 'local_models' AND enabled",
    )
    .execute(db.system())
    .await
    .map_err(db_err)?;
    Ok(())
}

async fn places(tx: &mut Tx, name: &str) -> Result<Places, Error> {
    sqlx::query_as(
        "WITH own AS (SELECT id FROM model_providers WHERE kind = 'local_models')
         SELECT
            (SELECT count(*) FROM model_routes WHERE model = $1 AND provider_id IN (SELECT id FROM own)) AS profiles,
            (SELECT count(*) FROM media_routes WHERE model = $1 AND provider_id IN (SELECT id FROM own)) AS creations,
            (SELECT count(*) FROM voice_settings
              WHERE (mode = 'provider' AND stt_model = $1 AND provider_id IN (SELECT id FROM own))
                 OR (speak_mode = 'provider' AND tts_model = $1 AND speak_provider_id IN (SELECT id FROM own))) AS voices,
            (SELECT count(*) FROM model_choices
              WHERE model = $1 AND provider_id IN (SELECT id FROM own)) AS choices,
            EXISTS (SELECT 1 FROM instance_settings
              WHERE embedding_mode = 'provider' AND embedding_model = $1
                AND embedding_provider_id IN (SELECT id FROM own)) AS memory_search",
    )
    .bind(name)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

/// What the audit log keeps of an administrator's action on a model.
pub fn record<'a>(
    action: &'a str,
    scope: bragnan_db::Scope,
    name: Option<&str>,
    metadata: Value,
) -> AuditEntry<'a> {
    AuditEntry {
        tenant_id: Some(scope.tenant_id),
        actor_type: "user",
        actor_id: Some(scope.user_id),
        target_type: Some("local_model"),
        target_id: name.map(str::to_owned),
        metadata,
        ..AuditEntry::new(action, "success")
    }
}

/// Runs in the worker: moves the installs along and keeps the provider in line with what the
/// service has, also after it or Bragnan restarted.
pub async fn follow(db: Db, models: Option<LocalModels>, shutdown: CancellationToken) {
    let Some(models) = models else {
        if let Err(e) = put_aside(&db).await {
            tracing::error!(error = %e.message, "the provider of the local models could not be put aside");
        }
        return;
    };
    let mut synced: Option<tokio::time::Instant> = None;
    while !shutdown.is_cancelled() {
        if synced.is_none_or(|at| at.elapsed() >= REST) {
            match models.sync(&db).await {
                Ok(()) => synced = Some(tokio::time::Instant::now()),
                // It may still be starting.
                Err(e) => tracing::debug!(error = %e.message, "the local models are not known yet"),
            }
        }
        if let Err(e) = models.advance(&db).await {
            tracing::warn!(error = %e.message, "the installation of local models did not move");
        }
        tokio::select! {
            () = shutdown.cancelled() => {}
            () = tokio::time::sleep(FOLLOW_EVERY) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_model_is_for_comes_from_the_catalog_then_from_the_service() {
        let can = |words: &[&str]| words.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            uses(
                "somebody-s-model",
                &can(&["chat", "completion", "vision", "tokenize"])
            ),
            [Use::Chat, Use::Vision]
        );
        assert_eq!(uses("my-music-maker", &can(&["sound_generation"])), [Use::Music]);
        assert_eq!(uses("my-door-slam", &can(&["sound_generation"])), [Use::Sound]);
        assert!(uses("a-sorter", &can(&["rerank"])).is_empty());
        assert_eq!(uses("a-reader", &can(&["chat", "embeddings"])), [Use::Embedding]);
        let known = catalog::catalog()
            .iter()
            .find(|m| m.uses == [Use::Image])
            .map(|m| m.id.as_str());
        assert_eq!(uses(known.unwrap_or_default(), &can(&["chat"])), [Use::Image]);
    }

    #[test]
    fn a_refusal_names_what_is_missing() {
        let m = Machine {
            cores: 4,
            memory_mb: 4096,
            disk_free_mb: Some(1024),
            ..Machine::default()
        };
        let small = Needs {
            memory_mb: 1000,
            disk_mb: 500,
            gpu: false,
            slow_without_gpu: false,
        };
        assert_eq!(refusal(&m.assess(&small, false)), Some("disk_low"));
        assert_eq!(refusal(&m.assess(&small, true)), None);
        let large = Needs {
            memory_mb: 64_000,
            ..small
        };
        assert_eq!(refusal(&m.assess(&large, true)), Some("memory_low"));
    }
}

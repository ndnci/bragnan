// Sample text in other languages, on purpose. cspell:ignore acheter achète annule bezahle bezahlen borra borrar buche buchen cancela cancelar cancella cancellare commande compra comprar comprare devis elimina envia enviar Envoie envoie envoyer envía invia inviare kauf kaufe kaufen lösch lösche löschen manda paga pagar pagare prenota prenotare publie reserva reservar réserve réserver schicke schicken sende senden storniere stornieren supprime supprimer vire überweise
//! Memory in runs (ADR-0011): the instance's embedder, and the memory step that runs before the
//! agent loop — route the message to a context, retrieve what is relevant, and tell the user what
//! was used (`context.routed`, `memory.used`).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bragnan_core::config::{Filing, Mode};
use bragnan_core::error::Error;
use bragnan_db::{Db, Scope, Tx, db_err, sqlx};
use bragnan_memory::embed::{HashEmbedder, ProviderEmbedder, SharedEmbedder};
use bragnan_memory::local_models::{self, Catalog, Store};
use bragnan_memory::router::{self, RouteInput, Routed};
use bragnan_memory::search::{self, Hit, Query};
use bragnan_memory::store;
use bragnan_providers::ProviderKind;
use bragnan_vault::Envelope;
use serde_json::json;
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::events;
use crate::protocol::EventType;
use crate::runs::Run;

/// How long a built embedder is reused before the settings are read again.
const SETTINGS_TTL: Duration = Duration::from_secs(60);
/// The local model used when an administrator has not chosen one.
pub const DEFAULT_LOCAL_MODEL: &str = local_models::DEFAULT_MODEL;

#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct EmbeddingSettings {
    /// `local`, `provider` or `off`.
    pub mode: String,
    pub provider_id: Option<Uuid>,
    pub model: Option<String>,
    pub allow_remote: bool,
    /// The model whose vectors search uses (NULL until a model has covered everything).
    pub active: Option<String>,
}

pub async fn settings(tx: &mut Tx) -> Result<EmbeddingSettings, Error> {
    sqlx::query_as::<_, EmbeddingSettings>(
        "SELECT embedding_mode AS mode, embedding_provider_id AS provider_id, embedding_model AS model,
                embedding_allow_remote AS allow_remote, embedding_active AS active
         FROM instance_settings LIMIT 1",
    )
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

impl EmbeddingSettings {
    /// The local model chosen, `None` when memory search does not run on this server.
    pub fn local_model(&self) -> Option<&str> {
        (self.mode == "local").then(|| self.model.as_deref().unwrap_or(DEFAULT_LOCAL_MODEL))
    }
}

/// Why memory search has no model: a code the app translates, and the same in English.
#[derive(Debug, Clone)]
pub struct NoModel {
    /// `off`, `not_installed`, `engine`, `worker`, `incomplete`, `provider`, `remote_refused` or
    /// `failed`.
    pub code: &'static str,
    pub message: String,
}

fn no_model(code: &'static str, message: impl Into<String>) -> NoModel {
    NoModel {
        code,
        message: message.into(),
    }
}

struct Cached {
    key: String,
    at: Instant,
    value: Result<SharedEmbedder, NoModel>,
    /// A model on this machine: it stays until the settings or its files change.
    keep: bool,
}

/// Where local models run. One copy is enough for an instance: the worker's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Runs {
    Here,
    InTheWorker,
}

/// The instance's embedder, built from `instance_settings` and reused while they do not change.
#[derive(Clone)]
pub struct Embedders {
    envelope: Envelope,
    mode: Mode,
    store: Store,
    runs: Runs,
    cached: Arc<Mutex<Option<Cached>>>,
}

/// What the instance can embed with right now.
#[derive(Debug, Clone)]
pub struct EmbedderState {
    pub settings_mode: String,
    /// The configured model's id (`local:…`, `provider:…`, `test:…`), when it is available.
    pub model: Option<String>,
    pub active: Option<String>,
    pub local: bool,
    pub problem: Option<NoModel>,
}

impl Embedders {
    /// `models_dir` holds local models, one directory per model (`<storage>/models/embeddings`).
    pub fn new(envelope: Envelope, mode: Mode, models_dir: PathBuf) -> Self {
        Self {
            envelope,
            mode,
            store: Store::new(models_dir, Catalog::builtin()),
            runs: Runs::Here,
            cached: Arc::new(Mutex::new(None)),
        }
    }

    /// The instance's embedder as its configuration says (the API adds [`Self::in_the_worker`]).
    pub fn from_config(cfg: &bragnan_core::config::Config, envelope: Envelope) -> Self {
        let e = Self::new(
            envelope,
            cfg.mode,
            cfg.storage_dir.join("models").join("embeddings"),
        );
        match cfg.test_embedding_catalog.as_deref().map(Catalog::from_file) {
            None => e,
            Some(Ok(catalog)) => e.with_catalog(catalog),
            Some(Err(error)) => {
                tracing::error!(%error, "BRAGNAN_TEST_EMBEDDING_CATALOG is not readable");
                e
            }
        }
    }

    /// For the API: local models stay in the worker, which is asked for the vector of a question.
    /// The model takes several hundred megabytes, and one copy of it is enough.
    pub fn in_the_worker(mut self) -> Self {
        self.runs = Runs::InTheWorker;
        self
    }

    /// Another catalog of local models (test instances).
    pub fn with_catalog(mut self, catalog: Arc<Catalog>) -> Self {
        self.store = Store::new(self.store.dir().to_path_buf(), catalog);
        self
    }

    /// The local models: their catalog and the files on the disk.
    pub fn store(&self) -> &Store {
        &self.store
    }

    /// Where model files may come from: the public internet, or a local server under test.
    pub fn download_policy(&self) -> bragnan_net::Policy {
        if self.mode == Mode::Test {
            bragnan_net::Policy::AllowPrivate
        } else {
            bragnan_net::Policy::PublicOnly
        }
    }

    /// Whether the instance can run local models: `Err` holds `build`, `library` (see
    /// [`local_models::engine`]) or `worker` when no worker is running.
    pub async fn engine(&self, db: &Db) -> Result<(), &'static str> {
        match self.runs {
            Runs::Here => local_models::engine(),
            Runs::InTheWorker => match crate::embedding_models::worker_machine(db).await {
                Some(m) => m.engine,
                None => Err("worker"),
            },
        }
    }

    /// Forget the built embedder (after an administrator changed the settings).
    pub async fn invalidate(&self) {
        *self.cached.lock().await = None;
    }

    /// The configured embedder (to compute vectors), or `None` when off or unavailable.
    pub async fn configured(&self, db: &Db, scope: Scope) -> Option<SharedEmbedder> {
        self.state_and_embedder(db, scope)
            .await
            .map(|(_, e)| e)
            .unwrap_or(None)
    }

    /// The embedder search may use: the configured one once its vectors are active.
    pub async fn for_search(&self, db: &Db, scope: Scope) -> Option<SharedEmbedder> {
        match self.state_and_embedder(db, scope).await {
            Ok((s, Some(e))) if s.active.as_deref() == Some(e.model()) => Some(e),
            _ => None,
        }
    }

    pub async fn state(&self, db: &Db, scope: Scope) -> Result<EmbedderState, Error> {
        self.state_and_embedder(db, scope).await.map(|(s, _)| s)
    }

    async fn state_and_embedder(
        &self,
        db: &Db,
        scope: Scope,
    ) -> Result<(EmbedderState, Option<SharedEmbedder>), Error> {
        let mut tx = db.scoped(scope).await?;
        let s = settings(&mut tx).await?;
        // A model installed, updated or removed meanwhile is another model.
        let files = s.local_model().and_then(|m| self.store.version(m));
        let key = format!(
            "{}|{:?}|{:?}|{}|{files:?}",
            s.mode, s.provider_id, s.model, s.allow_remote
        );
        let mut guard = self.cached.lock().await;
        let fresh = guard
            .as_ref()
            .is_some_and(|c| c.key == key && (c.keep || c.at.elapsed() < SETTINGS_TTL));
        if !fresh {
            // The previous model leaves the memory before the next one enters it.
            *guard = None;
            let value = self.build(db, &mut tx, scope, &s).await;
            if let Err(problem) = &value
                && s.mode != "off"
            {
                tracing::warn!(reason = %problem.message, "embeddings unavailable");
            }
            *guard = Some(Cached {
                key,
                at: Instant::now(),
                keep: s.mode == "local" && self.runs == Runs::Here && value.is_ok(),
                value,
            });
        }
        tx.commit().await.map_err(db_err)?;
        let c = guard
            .as_ref()
            .ok_or_else(|| Error::new(bragnan_core::error::ErrorKind::Internal, "embedder cache"))?;
        let embedder = c.value.as_ref().ok().cloned();
        let state = EmbedderState {
            settings_mode: s.mode.clone(),
            model: embedder.as_ref().map(|e| e.model().to_string()),
            active: s.active.clone(),
            local: embedder.as_ref().is_some_and(|e| e.local()),
            problem: c.value.as_ref().err().cloned(),
        };
        Ok((state, embedder))
    }

    async fn build(
        &self,
        db: &Db,
        tx: &mut Tx,
        scope: Scope,
        s: &EmbeddingSettings,
    ) -> Result<SharedEmbedder, NoModel> {
        match s.mode.as_str() {
            "off" => Err(no_model(
                "off",
                "Embeddings are turned off: search uses words only.",
            )),
            "provider" => {
                let (Some(id), Some(model)) = (s.provider_id, s.model.clone()) else {
                    return Err(no_model(
                        "incomplete",
                        "Choose a provider and an embedding model.",
                    ));
                };
                let (_, cfg) = crate::providers::config(tx, &self.envelope, scope, id)
                    .await
                    .map_err(|e| {
                        no_model(
                            "provider",
                            format!("The embedding provider is unavailable: {}", e.message),
                        )
                    })?;
                // A provider on this machine or the local network keeps private text at home.
                let local = cfg.allow_private || cfg.kind == ProviderKind::Ollama;
                if !local && !s.allow_remote {
                    return Err(no_model(
                        "remote_refused",
                        "The embedding provider is remote and sending private text outside the instance is not allowed.",
                    ));
                }
                let provider = bragnan_providers::build(cfg, self.mode).map_err(|e| {
                    no_model(
                        "provider",
                        format!("The embedding provider is misconfigured: {}", e.message),
                    )
                })?;
                let e = ProviderEmbedder::connect(provider, id, model, local)
                    .await
                    .map_err(|e| no_model("provider", e.message))?;
                Ok(Arc::new(e))
            }
            _ => {
                self.local(db, s.model.as_deref().unwrap_or(DEFAULT_LOCAL_MODEL))
                    .await
            }
        }
    }

    async fn local(&self, db: &Db, name: &str) -> Result<SharedEmbedder, NoModel> {
        let version = self.store.version(name);
        let engine = self.engine(db).await;
        if let (Some(version), Ok(())) = (&version, engine) {
            return match self.runs {
                Runs::InTheWorker => Ok(Arc::new(crate::query_vectors::AskWorker::new(
                    db.clone(),
                    format!("local:{name}@{version}"),
                ))),
                Runs::Here => self.load(name, version).await,
            };
        }
        // Test and demo instances have a stand-in, which also plays the installed model where
        // ONNX Runtime is missing.
        if let Some(h) = HashEmbedder::new(self.mode) {
            return Ok(Arc::new(h));
        }
        if version.is_none() {
            return Err(no_model(
                "not_installed",
                format!("The local embedding model “{name}” is not installed."),
            ));
        }
        Err(match engine {
            Err("worker") => no_model(
                "worker",
                "The worker, which runs the local embedding model, is not running.",
            ),
            _ => no_model("engine", "This server cannot run local embedding models."),
        })
    }

    #[cfg(feature = "local-embeddings")]
    async fn load(&self, name: &str, version: &str) -> Result<SharedEmbedder, NoModel> {
        let (dir, name, version) = (self.store.path(name), name.to_owned(), version.to_owned());
        tokio::task::spawn_blocking(move || {
            bragnan_memory::embed::LocalEmbedder::load(&dir, &name, &version)
                .map(|e| Arc::new(e) as SharedEmbedder)
        })
        .await
        .map_err(|_| no_model("failed", "The local embedding model crashed."))?
        .map_err(|e| no_model("failed", e.message))
    }

    #[cfg(not(feature = "local-embeddings"))]
    async fn load(&self, _: &str, _: &str) -> Result<SharedEmbedder, NoModel> {
        Err(no_model(
            "engine",
            "This server cannot run local embedding models.",
        ))
    }
}

// ── The memory step ─────────────────────────────────────────────────────────

/// What the memory step gives the run.
#[derive(Debug, Default)]
pub struct Recall {
    pub context_id: Option<Uuid>,
    /// The retrieval block for the system prompt (empty when nothing relevant was found).
    pub block: String,
    /// Topics the message could belong to when routing was unsure and the request acts on
    /// something: the agent should ask which one is meant.
    pub ask_between: Vec<String>,
    pub private: bool,
    /// The topic the message opened, named after its first words until it gets a better title.
    pub opened: Option<(Uuid, String)>,
}

/// Words that announce an action with consequences (several languages). Used only to decide
/// whether an ambiguous topic is worth a question.
const ACTION_WORDS: &[&str] = &[
    "send",
    "delete",
    "remove",
    "buy",
    "pay",
    "book",
    "cancel",
    "order",
    "transfer",
    "publish",
    "envoie",
    "envoyer",
    "supprime",
    "supprimer",
    "achète",
    "acheter",
    "paye",
    "payer",
    "réserve",
    "réserver",
    "annule",
    "annuler",
    "commande",
    "publie",
    "manda",
    "invia",
    "elimina",
    "compra",
    "paga",
    "prenota",
    "cancela",
    "borra",
    "envía",
    "reserva",
    "sende",
    "lösche",
    "kaufe",
    "bezahle",
    "buche",
    "storniere",
    // Found missing by the evaluation (E-001): imperatives and infinitives in de/it/es/fr/en.
    "schick",
    "schicke",
    "schicken",
    "senden",
    "lösch",
    "löschen",
    "kauf",
    "kaufen",
    "bezahlen",
    "buchen",
    "stornieren",
    "überweise",
    "cancella",
    "cancellare",
    "inviare",
    "comprare",
    "pagare",
    "prenotare",
    "envia",
    "enviar",
    "borrar",
    "comprar",
    "pagar",
    "reservar",
    "cancelar",
    "efface",
    "effacer",
    "vire",
    "purchase",
    "forward",
    "reply",
];

pub fn consequential(text: &str) -> bool {
    let lower = text.to_lowercase();
    lower
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| ACTION_WORDS.contains(&w))
}

fn hit_payload(h: &Hit) -> serde_json::Value {
    let snippet: String = h.content.chars().take(200).collect();
    json!({
        "kind": h.kind,
        "id": h.id,
        "status": h.status,
        "layer": h.layer,
        "score": h.score,
        "snippet": snippet,
        "source_id": h.citation.source_id,
        "source_title": h.citation.source_title,
        "heading": h.citation.heading,
    })
}

/// Routes the run's input message and retrieves relevant memory. Failures are logged and the run
/// continues without memory: remembering is a help, never a reason for a run to fail.
/// `arbiter` says which topic the message is about (none offline: the router's scores decide).
pub async fn recall(
    db: &Db,
    embedders: &Embedders,
    scope: Scope,
    run: &Run,
    instance: Filing,
    arbiter: Option<&dyn router::Arbiter>,
) -> Recall {
    match try_recall(db, embedders, scope, run, instance, arbiter).await {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(run_id = %run.id, error = %e.message, "memory step failed");
            Recall {
                context_id: run.context_id,
                ..Default::default()
            }
        }
    }
}

/// The topics, documents and entities behind what was found, without repeats.
async fn graph_nodes(tx: &mut Tx, hits: &[Hit], memories: &[Uuid]) -> Result<Vec<Uuid>, Error> {
    let mut nodes: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT entity_id FROM memory_mentions WHERE memory_id = ANY($1) LIMIT 20",
    )
    .bind(memories)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    for h in hits {
        nodes.extend(h.context_id);
        nodes.extend(h.citation.source_id);
    }
    nodes.sort_unstable();
    nodes.dedup();
    Ok(nodes)
}

struct OwnTopic {
    own: router::Own,
    /// What the automation is for.
    about: String,
}

/// The topic of the automation a request comes from: the one its last run was filed under, or moved to by the person. What
/// the run has to say is never looked at: a program that found the notes of a release about colours is not about colours.
async fn own_topic(tx: &mut Tx, run: &Run) -> Result<Option<OwnTopic>, Error> {
    if run.trigger != crate::runs::BY_AUTOMATION {
        return Ok(None);
    }
    let row: Option<(Uuid, String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT a.id, a.name, a.description, a.goal FROM runs r JOIN automations a ON a.id = r.automation_id WHERE r.id = $1",
    )
    .bind(run.id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    let Some((automation, title, description, goal)) = row else {
        return Ok(None);
    };
    // Until a run was filed this way, or its request moved by hand, where the runs before went was decided by what they found.
    let topic = sqlx::query_scalar(
        "SELECT r.context_id FROM runs r
           JOIN run_events e ON e.run_id = r.id AND e.type = 'context.routed'
          WHERE r.automation_id = $1 AND r.id <> $2 AND r.context_id IS NOT NULL
            AND (e.payload->>'by_automation' = 'true' OR e.payload->>'context_id' <> r.context_id::text)
          ORDER BY r.created_at DESC, e.seq DESC LIMIT 1",
    )
    .bind(automation)
    .bind(run.id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    let about = [Some(title.clone()), description, goal]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("\n");
    Ok(Some(OwnTopic {
        own: router::Own { title, topic },
        about,
    }))
}

async fn try_recall(
    db: &Db,
    embedders: &Embedders,
    scope: Scope,
    run: &Run,
    instance: Filing,
    arbiter: Option<&dyn router::Arbiter>,
) -> Result<Recall, Error> {
    let Some(message_id) = run.input_message_id else {
        return Ok(Recall {
            context_id: run.context_id,
            ..Default::default()
        });
    };
    let embedder = embedders.for_search(db, scope).await;
    let emb = embedder.as_deref();
    let mut tx = db.scoped(scope).await?;
    let (text, filed, private): (String, Option<Uuid>, bool) =
        sqlx::query_as("SELECT content, context_id, ephemeral FROM messages WHERE id = $1")
            .bind(message_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(db_err)?;
    let private = private || store::private_mode(&mut tx).await?;
    let locale = store::user_locale(&mut tx).await?;

    // A private message is not filed under a topic: it is deleted.
    // Nor is one that was filed before a pause or a restart: what was said of it stays on screen.
    let routed: Option<Routed> = if private || (filed.is_some() && filed == run.context_id) {
        None
    } else {
        let (near, asked_new): (Option<Uuid>, bool) =
            sqlx::query_as("SELECT near_context_id, new_topic FROM runs WHERE id = $1")
                .bind(run.id)
                .fetch_one(&mut *tx)
                .await
                .map_err(db_err)?;
        let person = matches!(run.trigger.as_str(), "user" | "channel");
        let filing = if person {
            filing(&mut tx, instance).await?
        } else {
            Filing::Auto
        };
        let learn = learns(&mut tx).await?;
        let own = own_topic(&mut tx, run).await?;
        let about = own.as_ref().map_or_else(|| text.clone(), |o| o.about.clone());
        let by_automation = own.is_some();
        let r = router::route(
            &mut tx,
            scope,
            emb,
            arbiter,
            &RouteInput {
                message_id,
                conversation_id: run.conversation_id,
                text: about,
                explicit_context: run.context_id,
                own: own.map(|o| o.own),
                near,
                asked_new: asked_new && person,
                person,
                filing,
                learn,
                consequential: consequential(&text),
            },
        )
        .await?;
        sqlx::query("UPDATE runs SET context_id = $2 WHERE id = $1")
            .bind(run.id)
            .bind(r.context_id)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        sqlx::query("UPDATE messages SET context_id = $2 WHERE id = $1")
            .bind(message_id)
            .bind(r.context_id)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        // It goes on from the version its topic is at.
        crate::versions::place(&mut tx, run.id).await?;
        if r.created {
            // The next request may be about it: found by meaning at once.
            request_embedding(&mut tx, scope).await?;
        }
        events::append(
            &mut tx,
            scope.tenant_id,
            run.id,
            None,
            EventType::ContextRouted,
            json!({
                "context_id": r.context_id,
                "title": r.title,
                "decision": r.decision,
                "confidence": r.confidence,
                "created": r.created,
                "ask": r.ask,
                "candidates": r.candidates,
                "from": r.from,
                "proposed": r.proposed,
                "learned": r.learned,
                // It joined a topic by itself: this is the title of one of its own, if that was wrong.
                "apart": r.joined.then(|| bragnan_memory::contexts::title_from(&text)),
                "asked_new": asked_new && person,
                // The next run of the automation answers in the same one.
                "by_automation": by_automation,
            }),
        )
        .await?;
        Some(r)
    };
    let context_id = routed.as_ref().map(|r| r.context_id).or(run.context_id);

    let mut q = Query::new(text, locale);
    q.context_id = context_id;
    let hits = search::search(&mut tx, emb, &q).await?;
    let used: Vec<Uuid> = hits
        .iter()
        .filter(|h| h.kind == search::HitKind::Memory)
        .map(|h| h.id)
        .collect();
    if !used.is_empty() && !private {
        store::mark_used(&mut tx, &used).await?;
    }
    if !hits.is_empty() {
        // What these passages are about, as nodes of the memory graph: the home screen lights them.
        let nodes = graph_nodes(&mut tx, &hits, &used).await?;
        events::append(
            &mut tx,
            scope.tenant_id,
            run.id,
            None,
            EventType::MemoryUsed,
            json!({
                "strategy": if emb.is_some() { "hybrid" } else { "lexical" },
                "items": hits.iter().map(hit_payload).collect::<Vec<_>>(),
                "nodes": nodes,
            }),
        )
        .await?;
    }
    tx.commit().await.map_err(db_err)?;

    let ask_between = match &routed {
        Some(r) if r.ask => r.candidates.iter().map(|c| c.title.clone()).collect(),
        _ => Vec::new(),
    };
    Ok(Recall {
        context_id,
        // The topic of an automation has the name of the automation.
        opened: routed
            .filter(|r| r.created && run.trigger != crate::runs::BY_AUTOMATION)
            .map(|r| (r.context_id, r.title)),
        block: if hits.is_empty() {
            String::new()
        } else {
            search::render_for_prompt(&hits)
        },
        ask_between,
        private,
    })
}

// ── Background embedding ────────────────────────────────────────────────────

/// Queue and job kinds of memory work (ingestion, embeddings,).
pub const MEMORY_QUEUE: &str = "memory";
pub const EMBED_KIND: &str = "memory.embed";

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct EmbedJob {
    pub tenant_id: Uuid,
    pub user_id: Uuid,
}

/// Asks the worker to compute missing vectors for the user soon. Requests made within the same
/// few seconds share one job; a periodic sweep catches anything left over.
pub async fn request_embedding(tx: &mut Tx, scope: Scope) -> Result<(), Error> {
    let now = time::OffsetDateTime::now_utc();
    let bucket = now.unix_timestamp() / 15;
    let job = bragnan_queue::NewJob::new(
        MEMORY_QUEUE,
        EMBED_KIND,
        json!(EmbedJob {
            tenant_id: scope.tenant_id,
            user_id: scope.user_id
        }),
    )
    .tenant(scope.tenant_id)
    .run_at(now + time::Duration::seconds(3))
    .idempotency_key(format!("memory.embed:{}:{bucket}", scope.user_id));
    bragnan_queue::Queue::enqueue_in(tx, job).await?;
    Ok(())
}

pub const INGEST_KIND: &str = "memory.ingest";
pub const SWEEP_KIND: &str = "memory.sweep";

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct IngestJob {
    pub tenant_id: Uuid,
    pub user_id: Uuid,
    pub source_id: Uuid,
}

/// Queues the extraction and indexing of a stored source (in the caller's transaction).
pub async fn request_ingest(tx: &mut Tx, scope: Scope, source_id: Uuid) -> Result<(), Error> {
    enqueue_ingest(tx, scope, source_id, format!("memory.ingest:{source_id}")).await
}

/// The same for a source that could not be read, when the person asks for another try.
pub async fn request_ingest_again(tx: &mut Tx, scope: Scope, source_id: Uuid) -> Result<(), Error> {
    let key = format!("memory.ingest:{source_id}:{}", bragnan_core::ids::new_id());
    enqueue_ingest(tx, scope, source_id, key).await
}

async fn enqueue_ingest(tx: &mut Tx, scope: Scope, source_id: Uuid, key: String) -> Result<(), Error> {
    let job = bragnan_queue::NewJob::new(
        MEMORY_QUEUE,
        INGEST_KIND,
        json!(IngestJob {
            tenant_id: scope.tenant_id,
            user_id: scope.user_id,
            source_id
        }),
    )
    .tenant(scope.tenant_id)
    .max_attempts(3)
    .idempotency_key(key);
    bragnan_queue::Queue::enqueue_in(tx, job).await?;
    Ok(())
}

/// Whether this person's requests are filed by themselves: as they prefer, else as the instance does.
pub async fn filing(tx: &mut Tx, instance: Filing) -> Result<Filing, Error> {
    let wish = bragnan_identity::profile::preferences(tx).await?.topics;
    Ok(Filing::parse(&wish).unwrap_or(instance))
}

/// Whether the topics this person chooses by hand teach the router (ADR-0134).
pub async fn learns(tx: &mut Tx) -> Result<bool, Error> {
    let p = bragnan_identity::profile::preferences(tx).await?;
    Ok(p.corrections && p.corrections_topics)
}

/// What the person said no to by filing a request under `chosen`; `None` when they changed nothing.
/// Staying where it is counts when another place was proposed.
async fn refused(
    tx: &mut Tx,
    run: &Run,
    chosen: Uuid,
) -> Result<Option<Option<bragnan_memory::corrections::Refused>>, Error> {
    use bragnan_memory::corrections::Refused;
    let said: Option<serde_json::Value> = sqlx::query_scalar(
        "SELECT payload FROM run_events WHERE run_id = $1 AND type = 'context.routed' ORDER BY seq DESC LIMIT 1",
    )
    .bind(run.id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    let said = said.unwrap_or_default();
    if run.context_id == Some(chosen) {
        let proposed = &said["proposed"];
        if proposed.is_null() {
            return Ok(None);
        }
        let there = proposed["context_id"].as_str().and_then(|id| id.parse().ok());
        return Ok(Some(Some(there.map_or(Refused::New, Refused::Topic))));
    }
    // A topic opened for it alone goes away with it: what they refused is a topic of its own.
    let opened = said["created"] == true && said["decision"] != "user";
    Ok(Some(match run.context_id {
        Some(_) if opened => Some(Refused::New),
        left => left.map(Refused::Topic),
    }))
}

/// Where the person moves an exchange the router filed under the wrong topic.
pub enum Refile {
    /// One of the person's topics.
    Existing(Uuid),
    /// A new topic with this title.
    New(String),
}

/// The topic an exchange now belongs to.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Refiled {
    pub context_id: Uuid,
    pub title: String,
    pub created: bool,
}

/// Moves a run's request and its replies to another topic: the correction of an automatic
/// attachment. The conversation follows, so the next messages are routed there too; the topics'
/// activity records the move as the person's, and the run gets a new `context.routed` event.
pub async fn refile(tx: &mut Tx, scope: Scope, run_id: Uuid, to: Refile) -> Result<Refiled, Error> {
    use bragnan_core::error::ErrorKind;
    use bragnan_memory::contexts;

    let run = crate::runs::get(tx, run_id).await?;
    let Some(message_id) = run.input_message_id.filter(|_| run.parent_run_id.is_none()) else {
        return Err(Error::new(
            ErrorKind::Conflict,
            "Only a request someone made can be moved to another topic.",
        ));
    };
    let ephemeral: bool = sqlx::query_scalar("SELECT ephemeral FROM messages WHERE id = $1")
        .bind(message_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?
        .ok_or_else(Error::not_found)?;
    if ephemeral {
        return Err(Error::new(
            ErrorKind::Conflict,
            "Private messages are not filed under a topic.",
        ));
    }
    let (context_id, created) = match to {
        Refile::Existing(id) => (id, false),
        Refile::New(title) => {
            let ws = store::personal_workspace(tx).await?;
            let locale = store::user_locale(tx).await?;
            let lang = store::text_config(&title, &locale);
            let c = contexts::create(tx, scope, ws, &title, "topic", lang, "user").await?;
            (c.id, true)
        }
    };
    let lesson = if learns(tx).await? {
        refused(tx, &run, context_id).await?
    } else {
        bragnan_memory::corrections::outdated(tx, message_id, context_id).await?;
        None
    };
    let ids: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM messages WHERE id = $1 OR run_id = $2 ORDER BY created_at")
            .bind(message_id)
            .bind(run_id)
            .fetch_all(&mut **tx)
            .await
            .map_err(db_err)?;
    for id in ids {
        contexts::attach_message(
            tx,
            scope,
            id,
            context_id,
            "user",
            json!({ "correction": true, "run_id": run_id }),
        )
        .await?;
    }
    if let Some(no) = lesson {
        bragnan_memory::corrections::learn(tx, scope, message_id, context_id, no).await?;
    }
    // What was learned from it goes with it.
    sqlx::query(
        "UPDATE memory_items SET context_id = $2
         WHERE message_id IN (SELECT id FROM messages WHERE id = $1 OR run_id = $3)",
    )
    .bind(message_id)
    .bind(context_id)
    .bind(run_id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    sqlx::query("UPDATE runs SET context_id = $2 WHERE id = $1")
        .bind(run_id)
        .bind(context_id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    sqlx::query("UPDATE conversations SET context_id = $2 WHERE id = $1")
        .bind(run.conversation_id)
        .bind(context_id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    crate::versions::moved(tx, run_id).await?;
    // The topic opened for it alone goes too.
    if let Some(left) = run.context_id.filter(|c| *c != context_id) {
        contexts::drop_if_empty(tx, left).await?;
    }
    let title: String = sqlx::query_scalar("SELECT title FROM contexts WHERE id = $1")
        .bind(context_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    events::append(
        tx,
        scope.tenant_id,
        run_id,
        None,
        EventType::ContextRouted,
        json!({
            "context_id": context_id,
            "title": title,
            "decision": "user",
            "confidence": 1.0,
            "created": created,
            "ask": false,
            "candidates": [],
        }),
    )
    .await?;
    Ok(Refiled {
        context_id,
        title,
        created,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_that_announce_an_action() {
        assert!(consequential("Envoie le devis à Paul"));
        assert!(consequential("please delete that file"));
        assert!(!consequential("what did we say about the trip?"));
    }
}

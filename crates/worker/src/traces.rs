//! What each request did, sent to the tracking tool of whoever runs the instance (ADR-0207): Langfuse, or anything
//! that takes OpenTelemetry traces (OTLP over HTTP, in JSON).
//!
//! Durations, names of tools and models, tokens, costs and how it ended. Never a word of anyone: no message, no
//! answer, no title, no address, no error text. Private conversations are left out altogether.
//!
//! Only what ended is sent, a little later, from the database: a tool that is slow or away slows no request.

use std::time::Duration;

use bragnan_core::Error;
use bragnan_core::config::{TracesConfig, TracesService};
use bragnan_db::{Db, db_err, sqlx, tries};
use serde_json::{Value, json};
use sqlx::types::Uuid;
use time::OffsetDateTime;
use tokio_util::sync::CancellationToken;

const EVERY: Duration = Duration::from_secs(15);
const TIMEOUT: Duration = Duration::from_secs(30);
/// Requests looked at together, and steps sent in one message: about three megabytes at most.
const RUNS: i64 = 50;
const STEPS: i64 = 2000;
/// Messages in a row before the next turn, after the tool was away.
const IN_A_ROW: usize = 20;
/// The kind of its tries: what Health calls it.
const KIND: &str = "traces";
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Runs until the settings change or the worker stops.
pub async fn run(db: Db, cfg: Option<TracesConfig>, shutdown: CancellationToken) {
    if let Err(e) = prepare(&db, cfg.as_ref()).await {
        tracing::warn!(error = %e.message, "the traces could not be prepared");
    }
    let Some(cfg) = cfg else { return };
    // Without an end: one light question to the database. What fails is counted by `tries`, and ends.
    let mut tick = tokio::time::interval(EVERY);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            () = shutdown.cancelled() => return,
            _ = tick.tick() => {}
        }
        for _ in 0..IN_A_ROW {
            match turn(&db, &cfg).await {
                Ok(true) if !shutdown.is_cancelled() => {}
                Ok(_) => break,
                Err(e) => {
                    tracing::warn!(error = %e.message, "the traces were not sent");
                    break;
                }
            }
        }
    }
}

/// Off, nothing is kept of where it was. On, it starts from now, and what an older address or key made fail is
/// forgotten.
pub async fn prepare(db: &Db, cfg: Option<&TracesConfig>) -> Result<(), Error> {
    let now = cfg.map(key);
    sqlx::query("DELETE FROM tries WHERE kind = $1 AND key IS DISTINCT FROM $2")
        .bind(KIND)
        .bind(&now)
        .execute(db.system())
        .await
        .map_err(db_err)?;
    let cursor = if cfg.is_some() {
        "INSERT INTO trace_cursor DEFAULT VALUES ON CONFLICT DO NOTHING"
    } else {
        "DELETE FROM trace_cursor"
    };
    sqlx::query(cursor)
        .execute(db.system())
        .await
        .map(|_| ())
        .map_err(db_err)
}

/// Sends what ended since the last time. `true`: there is more.
pub async fn turn(db: &Db, cfg: &TracesConfig) -> Result<bool, Error> {
    let pool = db.system();
    let key = key(cfg);
    if !tries::may(pool, &key).await? {
        return Ok(false);
    }
    let from: Option<(OffsetDateTime, Uuid)> = sqlx::query_as(
        "UPDATE trace_cursor SET busy_until = now() + interval '2 minutes' WHERE busy_until <= now()
         RETURNING finished_at, run_id",
    )
    .fetch_optional(pool)
    .await
    .map_err(db_err)?;
    let Some(from) = from else { return Ok(false) };
    let sent = batch(db, cfg, &key, from).await;
    // Whatever happened: the next turn need not wait for the two minutes.
    let (reached, more) = match &sent {
        Ok(Some((reached, more))) => (Some(*reached), *more),
        _ => (None, false),
    };
    sqlx::query(
        "UPDATE trace_cursor SET busy_until = now(), finished_at = coalesce($1, finished_at), run_id = coalesce($2, run_id)",
    )
    .bind(reached.map(|r| r.0))
    .bind(reached.map(|r| r.1))
    .execute(pool)
    .await
    .map_err(db_err)?;
    sent.map(|_| more)
}

type Place = (OffsetDateTime, Uuid);

/// Where it got to, and whether there is more; `None` when nothing could be sent, or nothing ended.
async fn batch(db: &Db, cfg: &TracesConfig, key: &str, from: Place) -> Result<Option<(Place, bool)>, Error> {
    let mut runs = ended(db, from).await?;
    let full = runs.len() as i64 == RUNS;
    let mut steps = 0;
    let fit = runs
        .iter()
        .take_while(|r| {
            let first = steps == 0;
            steps += r.steps.clamp(1, STEPS);
            first || steps <= STEPS
        })
        .count();
    let cut = fit < runs.len();
    runs.truncate(fit);
    let Some(last) = runs.last() else { return Ok(None) };
    let reached = (last.finished_at, last.id);
    runs.retain(|r| !r.private);
    if !runs.is_empty() {
        let steps = steps_of(db, &runs).await?;
        match send(cfg, &message(cfg, &runs, &steps)).await {
            Ok(()) => tries::worked(db.system(), key).await?,
            Err(No::Later(why)) => {
                tries::failed(db.system(), key, &why, tries::PATIENT).await?;
                return Ok(None);
            }
            // The same message would be refused again: nothing more until somebody looks at it.
            Err(No::Never(why)) => {
                tries::failed(db.system(), key, &why, tries::ONCE).await?;
                return Ok(None);
            }
        }
    }
    Ok(Some((reached, full || cut)))
}

/// The tries of these settings: another address or another key starts again.
fn key(cfg: &TracesConfig) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(&cfg.endpoint);
    for (name, value) in &cfg.headers {
        h.update([0]);
        h.update(name);
        h.update([0]);
        h.update(value.expose());
    }
    format!("{KIND}:{}", hex(&h.finalize()[..6]))
}

#[derive(sqlx::FromRow)]
struct Ended {
    id: Uuid,
    /// The request it helps, or itself.
    root: Uuid,
    parent_run_id: Option<Uuid>,
    parent_step_id: Option<Uuid>,
    user_id: Uuid,
    conversation_id: Uuid,
    trigger: String,
    status: String,
    error_code: Option<String>,
    started_at: OffsetDateTime,
    finished_at: OffsetDateTime,
    private: bool,
    steps: i64,
}

/// The next requests that ended, the oldest first. What ended a day ago or more is not worth the wait of the rest
/// once the tool is back; what ended this very second may have a neighbour not written yet.
async fn ended(db: &Db, from: Place) -> Result<Vec<Ended>, Error> {
    sqlx::query_as(
        "SELECT r.id, top.id AS root, r.parent_run_id, r.parent_step_id, r.user_id, r.conversation_id, r.trigger,
                r.status::text AS status, r.error_code, coalesce(r.started_at, r.created_at) AS started_at, r.finished_at,
                (c.private IS NOT NULL OR tc.private IS NOT NULL) AS private,
                (SELECT count(*) FROM run_steps s WHERE s.run_id = r.id) AS steps
           FROM runs r
           JOIN LATERAL (
                WITH RECURSIVE up AS (
                    SELECT r.id AS id, r.parent_run_id AS parent
                    UNION ALL
                    SELECT p.id, p.parent_run_id FROM runs p JOIN up ON p.id = up.parent
                ) SELECT id FROM up WHERE parent IS NULL
           ) top ON true
           JOIN runs t ON t.id = top.id
           JOIN conversations c ON c.id = r.conversation_id
           JOIN conversations tc ON tc.id = t.conversation_id
          WHERE r.finished_at IS NOT NULL AND r.status IN ('succeeded', 'failed', 'cancelled')
            AND (r.finished_at, r.id) > ($1, $2)
            AND r.finished_at > now() - interval '1 day' AND r.finished_at < now() - interval '10 seconds'
          ORDER BY r.finished_at, r.id LIMIT $3",
    )
    .bind(from.0)
    .bind(from.1)
    .bind(RUNS)
    .fetch_all(db.system())
    .await
    .map_err(db_err)
}

#[derive(sqlx::FromRow)]
struct Step {
    id: Uuid,
    run_id: Uuid,
    parent_step_id: Option<Uuid>,
    kind: String,
    status: String,
    tool: Option<String>,
    model: Option<String>,
    started_at: OffsetDateTime,
    finished_at: Option<OffsetDateTime>,
    /// The kind of the service, as `openai`; its name is the words of whoever added it.
    provider: Option<String>,
    tokens_in: Option<i64>,
    tokens_out: Option<i64>,
    cached: Option<i64>,
    reasoning: Option<i64>,
    /// Only when the price of all of it is known.
    cost_micros: Option<i64>,
    currency: Option<String>,
}

async fn steps_of(db: &Db, runs: &[Ended]) -> Result<Vec<Step>, Error> {
    let ids: Vec<Uuid> = runs.iter().map(|r| r.id).collect();
    sqlx::query_as(
        "WITH used AS (
            SELECT u.step_id, max(p.kind) AS provider, max(u.model) AS model, max(u.currency) AS currency,
                   sum(u.tokens_in)::bigint AS tokens_in, sum(u.tokens_out)::bigint AS tokens_out,
                   sum(u.cached_tokens)::bigint AS cached, sum(u.reasoning_tokens)::bigint AS reasoning,
                   CASE WHEN bool_and(u.cost_micros IS NOT NULL) AND count(DISTINCT u.currency) = 1
                        THEN sum(u.cost_micros)::bigint END AS cost_micros
              FROM runs r
              JOIN usage_records u ON u.tenant_id = r.tenant_id AND u.user_id = r.user_id AND u.run_id = r.id
                   AND u.created_at BETWEEN r.created_at AND r.finished_at + interval '1 minute'
              LEFT JOIN model_providers p ON p.id = u.provider_id
             WHERE r.id = ANY ($1) AND u.step_id IS NOT NULL
             GROUP BY u.step_id
         ), numbered AS (
            SELECT s.*, row_number() OVER (PARTITION BY s.run_id ORDER BY s.created_at, s.id) AS n
              FROM run_steps s WHERE s.run_id = ANY ($1)
         )
         SELECT s.id, s.run_id, s.parent_step_id, s.kind, s.status::text AS status, s.tool,
                coalesce(u.model, s.model) AS model, coalesce(s.started_at, s.created_at) AS started_at, s.finished_at,
                u.provider, u.tokens_in, u.tokens_out, u.cached, u.reasoning, u.cost_micros, u.currency
           FROM numbered s LEFT JOIN used u ON u.step_id = s.id
          WHERE s.n <= $2 ORDER BY s.run_id, s.n",
    )
    .bind(&ids)
    .bind(STEPS)
    .fetch_all(db.system())
    .await
    .map_err(db_err)
}

// ── The message ──────────────────────────────────────────────────────────────

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The half of an identifier drawn at random: the other one is the time, which two steps can share.
fn span_id(id: Uuid) -> String {
    hex(&id.as_bytes()[8..])
}

/// As the format wants whole numbers of 64 bits: in quotes.
fn nanos(at: OffsetDateTime) -> String {
    at.unix_timestamp_nanos().to_string()
}

#[derive(Default)]
struct Attributes(Vec<Value>);

impl Attributes {
    fn text(&mut self, key: &str, value: impl Into<String>) {
        self.0
            .push(json!({ "key": key, "value": { "stringValue": value.into() } }));
    }

    fn whole(&mut self, key: &str, value: Option<i64>) {
        if let Some(v) = value {
            self.0
                .push(json!({ "key": key, "value": { "intValue": v.to_string() } }));
        }
    }

    fn number(&mut self, key: &str, value: f64) {
        self.0
            .push(json!({ "key": key, "value": { "doubleValue": value } }));
    }
}

/// In the numbers of the format: a span that stays inside, or that asks another service.
const INTERNAL: u8 = 1;
const CLIENT: u8 = 3;

struct Span {
    trace: Uuid,
    id: String,
    parent: Option<String>,
    name: String,
    kind: u8,
    from: OffsetDateTime,
    to: OffsetDateTime,
    failed: bool,
    attributes: Attributes,
}

impl Span {
    fn json(self) -> Value {
        let mut v = json!({
            "traceId": hex(self.trace.as_bytes()),
            "spanId": self.id,
            "name": self.name,
            "kind": self.kind,
            "startTimeUnixNano": nanos(self.from),
            "endTimeUnixNano": nanos(self.to.max(self.from)),
            "attributes": self.attributes.0,
            "status": if self.failed { json!({ "code": 2 }) } else { json!({}) },
        });
        if let Some(parent) = self.parent {
            v["parentSpanId"] = json!(parent);
        }
        v
    }
}

/// `gen_ai.*`: the names OpenTelemetry gives to what a model and its tools do.
fn message(cfg: &TracesConfig, runs: &[Ended], steps: &[Step]) -> Value {
    let langfuse = cfg.service == TracesService::Langfuse;
    let mut spans = Vec::with_capacity(runs.len() + steps.len());
    for r in runs {
        spans.push(request(r, langfuse).json());
        spans.extend(
            steps
                .iter()
                .filter(|s| s.run_id == r.id)
                .map(|s| step(s, r, langfuse).json()),
        );
    }
    let mut resource = Attributes::default();
    resource.text("service.name", "bragnan");
    resource.text("service.version", VERSION);
    json!({ "resourceSpans": [{
        "resource": { "attributes": resource.0 },
        "scopeSpans": [{ "scope": { "name": "bragnan", "version": VERSION }, "spans": spans }],
    }] })
}

/// Who and which conversation, by numbers that mean nothing outside of this instance.
fn whose(a: &mut Attributes, r: &Ended) {
    a.text("user.id", r.user_id.to_string());
    a.text("session.id", r.conversation_id.to_string());
    a.text("gen_ai.conversation.id", r.conversation_id.to_string());
}

fn request(r: &Ended, langfuse: bool) -> Span {
    let failed = r.status == "failed";
    let mut a = Attributes::default();
    whose(&mut a, r);
    a.text("gen_ai.operation.name", "invoke_agent");
    a.text("gen_ai.agent.name", "bragnan");
    a.text("bragnan.trigger", &r.trigger);
    a.text("bragnan.status", &r.status);
    if failed {
        a.text("error.type", r.error_code.as_deref().unwrap_or("_OTHER"));
    }
    if langfuse {
        a.text("langfuse.observation.type", "agent");
        if r.parent_run_id.is_none() {
            a.text("langfuse.trace.name", format!("bragnan {}", r.trigger));
        }
        level(&mut a, &r.status);
    }
    Span {
        trace: r.root,
        id: span_id(r.id),
        parent: r.parent_step_id.or(r.parent_run_id).map(span_id),
        name: "invoke_agent bragnan".into(),
        kind: INTERNAL,
        from: r.started_at,
        to: r.finished_at,
        failed,
        attributes: a,
    }
}

/// A tool is named by a program. Anything else could be somebody's words.
fn is_name(tool: &str) -> bool {
    (1..=128).contains(&tool.len())
        && tool
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.:/".contains(&b))
}

fn step(s: &Step, r: &Ended, langfuse: bool) -> Span {
    let failed = s.status == "failed";
    let mut a = Attributes::default();
    whose(&mut a, r);
    a.text("bragnan.step", &s.kind);
    a.text("bragnan.status", &s.status);
    let tool = s.tool.as_deref().map(|t| if is_name(t) { t } else { "_OTHER" });
    let (name, kind, observed) = match (s.kind.as_str(), tool, &s.model) {
        ("tool" | "approval" | "delegate", Some(tool), _) => {
            a.text("gen_ai.operation.name", "execute_tool");
            a.text("gen_ai.tool.name", tool);
            (format!("execute_tool {tool}"), INTERNAL, "tool")
        }
        (_, _, Some(model)) => {
            a.text("gen_ai.operation.name", "chat");
            (format!("chat {model}"), CLIENT, "generation")
        }
        (other, ..) => (other.to_owned(), INTERNAL, "span"),
    };
    if let Some(model) = &s.model {
        a.text("gen_ai.request.model", model);
        a.text("gen_ai.provider.name", s.provider.as_deref().unwrap_or("_OTHER"));
    }
    a.whole("gen_ai.usage.input_tokens", s.tokens_in);
    a.whole("gen_ai.usage.output_tokens", s.tokens_out);
    a.whole("gen_ai.usage.cache_read.input_tokens", s.cached);
    a.whole("gen_ai.usage.reasoning.output_tokens", s.reasoning);
    if let (Some(cost), Some(currency)) = (s.cost_micros, &s.currency) {
        let cost = cost as f64 / 1_000_000.0;
        a.number("bragnan.cost", cost);
        a.text("bragnan.currency", currency);
        // Read as US dollars by those who know this name.
        if currency == "USD" {
            a.number("gen_ai.usage.cost", cost);
        }
    }
    if failed {
        a.text("error.type", "_OTHER");
    }
    if langfuse {
        a.text("langfuse.observation.type", observed);
        level(&mut a, &s.status);
    }
    Span {
        trace: r.root,
        id: span_id(s.id),
        parent: Some(span_id(s.parent_step_id.unwrap_or(r.id))),
        name,
        kind,
        from: s.started_at,
        to: s.finished_at.unwrap_or(r.finished_at),
        failed,
        attributes: a,
    }
}

fn level(a: &mut Attributes, status: &str) {
    let level = match status {
        "failed" => "ERROR",
        "cancelled" | "uncertain" => "WARNING",
        _ => "DEFAULT",
    };
    a.text("langfuse.observation.level", level);
}

// ── Sending ──────────────────────────────────────────────────────────────────

enum No {
    /// It may take it another time.
    Later(String),
    /// It would say the same again.
    Never(String),
}

async fn send(cfg: &TracesConfig, message: &Value) -> Result<(), No> {
    let url = url_of(&cfg.endpoint)?;
    let host = url.host_str().unwrap_or_default().to_owned();
    let silent = || No::Later(format!("{host} does not answer."));
    // The address is the one an administrator wrote: a tool on their own network is a usual choice.
    let client = bragnan_net::client_for(&url, bragnan_net::Policy::AllowPrivate, TIMEOUT)
        .await
        .map_err(|_| silent())?;
    let mut request = client.post(url).json(message);
    for (name, value) in &cfg.headers {
        request = request.header(name, value.expose());
    }
    let mut res = request.send().await.map_err(|_| silent())?;
    let status = res.status();
    if status.is_success() {
        refused_in_part(&mut res).await;
        return Ok(());
    }
    let why = match status.as_u16() {
        401 | 403 => format!("{host} answered {status}: the key or the project is not right."),
        404 => format!("{host} answered {status}: there is nothing at {}.", cfg.endpoint),
        _ => format!("{host} answered {status}."),
    };
    // Those the format says to ask again.
    Err(match status.as_u16() {
        408 | 429 | 500 | 502 | 503 | 504 => No::Later(why),
        _ => No::Never(why),
    })
}

fn url_of(endpoint: &str) -> Result<reqwest::Url, No> {
    bragnan_net::validate_url(endpoint).map_err(|_| No::Never("The address is not right.".into()))
}

/// Part of what was sent may be left out: it is never sent again, only noted.
async fn refused_in_part(res: &mut reqwest::Response) {
    let mut body = Vec::new();
    while let Ok(Some(chunk)) = res.chunk().await {
        if body.len() + chunk.len() > 64 * 1024 {
            return;
        }
        body.extend_from_slice(&chunk);
    }
    let Ok(v) = serde_json::from_slice::<Value>(&body) else {
        return;
    };
    let rejected = &v["partialSuccess"]["rejectedSpans"];
    if rejected
        .as_str()
        .map_or(rejected.as_i64().unwrap_or(0) > 0, |s| s != "0")
    {
        tracing::warn!(%rejected, "the tracking tool left out part of the traces");
    }
}

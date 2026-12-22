//! Runs an evaluation in a throwaway database: loads the corpus, then measures retrieval per
//! strategy, isolation between users, forgetting and the context router.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use bragnan_db::{Db, Scope, db_err};
use bragnan_memory::embed::{Embedder, embed_pending};
use bragnan_memory::extract::extract;
use bragnan_memory::graph::EntityRef;
use bragnan_memory::router::{RouteInput, Thresholds};
use bragnan_memory::search::{self, Hit, HitKind, Query, Strategy};
use bragnan_memory::store::{NewMemory, Remembered};
use bragnan_memory::{forget, ingest, router, store};
use sqlx::Row;
use uuid::Uuid;

use crate::corpus::{Corpus, Gold, UserCorpus};
use crate::metrics::{mean, ndcg_at, pairwise_f1, percentile, recall_at, reciprocal_rank};
use crate::report::{
    Calibration, Forgetting, Isolation, Resources, RouterResult, SliceMetrics, StrategyResult,
};

/// Results returned per question.
pub const TOP_K: usize = 10;

/// A synthetic user loaded in the evaluation database.
pub struct Loaded {
    pub scope: Scope,
    pub workspace: Uuid,
    /// Memory item per fact, in corpus order.
    pub fact_ids: Vec<Uuid>,
}

async fn seed_user(db: &Db, tenant: Uuid, lang: &str, n: usize) -> anyhow::Result<(Scope, Uuid)> {
    let (user, ws, agent) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let pool = db.system();
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, 'eval') ON CONFLICT DO NOTHING")
        .bind(tenant)
        .execute(pool)
        .await?;
    sqlx::query("INSERT INTO users (id, tenant_id, email, display_name, locale) VALUES ($1, $2, $3, $4, $5)")
        .bind(user)
        .bind(tenant)
        .bind(format!("user{n}-{}@eval.invalid", user.simple()))
        .bind(format!("User {n}"))
        .bind(lang)
        .execute(pool)
        .await?;
    sqlx::query(
        "INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES ($1, $2, 'personal', 'Personal', $3)",
    )
    .bind(ws)
    .bind(tenant)
    .bind(user)
    .execute(pool)
    .await?;
    sqlx::query(
        "INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, 'owner')",
    )
    .bind(tenant)
    .bind(ws)
    .bind(user)
    .execute(pool)
    .await?;
    sqlx::query("INSERT INTO agents (id, tenant_id, workspace_id, owner_user_id) VALUES ($1, $2, $3, $4)")
        .bind(agent)
        .bind(tenant)
        .bind(ws)
        .bind(user)
        .execute(pool)
        .await?;
    Ok((
        Scope {
            tenant_id: tenant,
            user_id: user,
        },
        ws,
    ))
}

/// Embeds everything pending for the user.
async fn embed_all(db: &Db, scope: Scope, embedder: Option<&dyn Embedder>) -> anyhow::Result<()> {
    let Some(e) = embedder else { return Ok(()) };
    loop {
        let mut tx = db.scoped(scope).await?;
        let n = embed_pending(&mut tx, e, 64).await?;
        tx.commit().await.map_err(db_err)?;
        if n == 0 {
            return Ok(());
        }
    }
}

/// Loads users in two tenants (so isolation is checked across and within tenants).
pub async fn load(db: &Db, corpus: &Corpus, embedder: Option<&dyn Embedder>) -> anyhow::Result<Vec<Loaded>> {
    let tenants = [Uuid::now_v7(), Uuid::now_v7()];
    let mut out = Vec::new();
    for (n, u) in corpus.users.iter().enumerate() {
        let (scope, workspace) = seed_user(db, tenants[n % 2], &u.lang, n).await?;
        let mut tx = db.scoped(scope).await?;
        let mut fact_ids = Vec::new();
        for f in &u.facts {
            let r = store::remember(
                &mut tx,
                scope,
                NewMemory {
                    layer: "semantic".into(),
                    content: f.text.clone(),
                    status: "confirmed".into(),
                    author: "user".into(),
                    about: f
                        .about
                        .iter()
                        .map(|p| EntityRef {
                            name: p.clone(),
                            kind: "person".into(),
                        })
                        .collect(),
                    ..Default::default()
                },
            )
            .await?;
            let id = r
                .item()
                .map(|i| i.id)
                .ok_or_else(|| anyhow::anyhow!("fact not stored: {}", f.text))?;
            fact_ids.push(id);
        }
        for text in &u.noise {
            store::remember(
                &mut tx,
                scope,
                NewMemory {
                    layer: "episodic".into(),
                    content: text.clone(),
                    status: "confirmed".into(),
                    author: "user".into(),
                    ..Default::default()
                },
            )
            .await?;
        }
        for d in &u.documents {
            let added = ingest::add(
                &mut tx,
                scope,
                ingest::NewSource {
                    workspace_id: None,
                    context_id: None,
                    kind: "document".into(),
                    title: None,
                    origin: Some(d.file_name.clone()),
                    mime: "text/markdown".into(),
                    bytes: d.markdown.as_bytes().to_vec(),
                    shared: false,
                    knowledge: false,
                },
            )
            .await?;
            let id = added.source().id;
            let (kind, raw) = ingest::raw(&mut tx, id).await?;
            ingest::index(&mut tx, scope, id, extract(kind, &raw)).await?;
        }
        tx.commit().await.map_err(db_err)?;
        embed_all(db, scope, embedder).await?;
        out.push(Loaded {
            scope,
            workspace,
            fact_ids,
        });
    }
    Ok(out)
}

/// Retrieval strategies compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// Baseline: the most recent memories, no ranking (what "just keep the history" gives).
    Recent,
    Lexical,
    Vector,
    Hybrid,
    HybridNoMmr,
    HybridNoPriors,
    /// Hybrid, plus memories about people named in the question (entity graph), fused by RRF.
    GraphAssisted,
}

impl Method {
    pub fn name(self) -> &'static str {
        match self {
            Method::Recent => "recent (baseline)",
            Method::Lexical => "lexical",
            Method::Vector => "vector",
            Method::Hybrid => "hybrid",
            Method::HybridNoMmr => "hybrid without MMR",
            Method::HybridNoPriors => "hybrid without priors",
            Method::GraphAssisted => "graph-assisted hybrid",
        }
    }

    pub fn all(with_vectors: bool) -> Vec<Method> {
        let mut m = vec![Method::Recent, Method::Lexical];
        if with_vectors {
            m.push(Method::Vector);
        }
        m.extend([
            Method::Hybrid,
            Method::HybridNoMmr,
            Method::HybridNoPriors,
            Method::GraphAssisted,
        ]);
        m
    }
}

/// One retrieved result, reduced to what grading needs.
#[derive(Debug, Clone)]
struct Got {
    kind: HitKind,
    id: Uuid,
    content: String,
}

impl From<Hit> for Got {
    fn from(h: Hit) -> Self {
        Got {
            kind: h.kind,
            id: h.id,
            content: h.content,
        }
    }
}

fn query(text: &str, lang: &str, method: Method) -> Query {
    let mut q = Query::new(text, lang);
    q.limit = TOP_K;
    // Budgets large enough to measure ranking, not truncation.
    q.memory_budget = 4000;
    q.chunk_budget = 4000;
    match method {
        Method::Lexical => q.strategy = Strategy::Lexical,
        Method::Vector => q.strategy = Strategy::Vector,
        Method::HybridNoMmr => q.use_mmr = false,
        Method::HybridNoPriors => q.use_priors = false,
        _ => {}
    }
    q
}

async fn retrieve(
    db: &Db,
    scope: Scope,
    embedder: Option<&dyn Embedder>,
    text: &str,
    lang: &str,
    method: Method,
) -> anyhow::Result<Vec<Got>> {
    let mut tx = db.scoped(scope).await?;
    let got = match method {
        Method::Recent => sqlx::query(
            "SELECT id, content FROM memory_items WHERE user_id = app_user() AND superseded_at IS NULL
             ORDER BY created_at DESC LIMIT $1",
        )
        .bind(TOP_K as i64)
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .map(|r| Got {
            kind: HitKind::Memory,
            id: r.get("id"),
            content: r.get("content"),
        })
        .collect(),
        Method::GraphAssisted => {
            let hybrid: Vec<Got> = search::search(&mut tx, embedder, &query(text, lang, Method::Hybrid))
                .await?
                .into_iter()
                .map(Got::from)
                .collect();
            let linked: Vec<Got> = sqlx::query(
                "SELECT DISTINCT ON (m.id) m.id, m.content, m.created_at FROM entities e
                   JOIN memory_mentions mm ON mm.entity_id = e.id
                   JOIN memory_items m ON m.id = mm.memory_id AND m.superseded_at IS NULL
                 WHERE e.user_id = app_user() AND char_length(e.name) >= 3
                   AND position(lower(e.name) IN lower($1)) > 0
                 ORDER BY m.id, m.created_at DESC LIMIT $2",
            )
            .bind(text)
            .bind(TOP_K as i64)
            .fetch_all(&mut *tx)
            .await?
            .into_iter()
            .map(|r| Got {
                kind: HitKind::Memory,
                id: r.get("id"),
                content: r.get("content"),
            })
            .collect();
            rrf(&[hybrid, linked])
        }
        _ => search::search(&mut tx, embedder, &query(text, lang, method))
            .await?
            .into_iter()
            .map(Got::from)
            .collect(),
    };
    tx.commit().await.map_err(db_err)?;
    Ok(got)
}

/// Reciprocal rank fusion of ranked lists (k = 60), deduplicated by id.
fn rrf(lists: &[Vec<Got>]) -> Vec<Got> {
    let mut scores: HashMap<Uuid, (f64, Got)> = HashMap::new();
    for list in lists {
        for (rank, g) in list.iter().enumerate() {
            let e = scores.entry(g.id).or_insert_with(|| (0.0, g.clone()));
            e.0 += 1.0 / (60.0 + rank as f64 + 1.0);
        }
    }
    let mut v: Vec<(f64, Got)> = scores.into_values().collect();
    v.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.id.cmp(&b.1.id)));
    v.into_iter().take(TOP_K).map(|(_, g)| g).collect()
}

fn relevant(g: &Got, gold: &Gold, user: &Loaded) -> bool {
    match gold {
        Gold::Fact(i) => g.kind == HitKind::Memory && user.fact_ids.get(*i) == Some(&g.id),
        Gold::Passage(v) => g.kind == HitKind::Chunk && g.content.contains(v.as_str()),
    }
}

#[derive(Default)]
struct Scores {
    r1: Vec<f64>,
    r5: Vec<f64>,
    rr: Vec<f64>,
    ndcg: Vec<f64>,
}

impl Scores {
    fn add(&mut self, ranked: &[bool]) {
        self.r1.push(recall_at(ranked, 1));
        self.r5.push(recall_at(ranked, 5));
        self.rr.push(reciprocal_rank(ranked));
        self.ndcg.push(ndcg_at(ranked, 10));
    }

    fn slice(&self) -> SliceMetrics {
        SliceMetrics {
            questions: self.r1.len(),
            recall_at_1: mean(&self.r1),
            recall_at_5: mean(&self.r5),
            mrr: mean(&self.rr),
            ndcg_at_10: mean(&self.ndcg),
        }
    }
}

/// Retrieval quality and latency per strategy.
pub async fn retrieval(
    db: &Db,
    corpus: &Corpus,
    users: &[Loaded],
    embedder: Option<&dyn Embedder>,
) -> anyhow::Result<Vec<StrategyResult>> {
    let mut out = Vec::new();
    for method in Method::all(embedder.is_some()) {
        let (mut all, mut same, mut cross, mut passages) = (
            Scores::default(),
            Scores::default(),
            Scores::default(),
            Scores::default(),
        );
        let mut latencies = Vec::new();
        for (u, loaded) in corpus.users.iter().zip(users) {
            for q in &u.questions {
                let started = Instant::now();
                let got = retrieve(db, loaded.scope, embedder, &q.text, &q.lang, method).await?;
                latencies.push(started.elapsed().as_secs_f64() * 1000.0);
                let ranked: Vec<bool> = got.iter().map(|g| relevant(g, &q.gold, loaded)).collect();
                all.add(&ranked);
                match q.gold {
                    Gold::Passage(_) => passages.add(&ranked),
                    Gold::Fact(_) if q.cross_lingual => cross.add(&ranked),
                    Gold::Fact(_) => same.add(&ranked),
                }
            }
        }
        out.push(StrategyResult {
            strategy: method.name().into(),
            overall: all.slice(),
            same_language_facts: same.slice(),
            cross_lingual_facts: cross.slice(),
            document_passages: passages.slice(),
            latency_ms_p50: percentile(&latencies, 50.0),
            latency_ms_p95: percentile(&latencies, 95.0),
        });
    }
    Ok(out)
}

/// Owner of each retrieved row, read outside RLS.
async fn owners(db: &Db, got: &[Got]) -> anyhow::Result<Vec<Uuid>> {
    let mut out = Vec::new();
    for g in got {
        let table = match g.kind {
            HitKind::Memory => "memory_items",
            HitKind::Chunk => "chunks",
        };
        let owner: Uuid = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT user_id FROM {table} WHERE id = $1"
        )))
        .bind(g.id)
        .fetch_one(db.system())
        .await?;
        out.push(owner);
    }
    Ok(out)
}

/// Every result of every question belongs to the asking user, including when a user asks with
/// another user's exact words.
pub async fn isolation(
    db: &Db,
    corpus: &Corpus,
    users: &[Loaded],
    embedder: Option<&dyn Embedder>,
) -> anyhow::Result<Isolation> {
    let mut report = Isolation::default();
    for (i, (u, loaded)) in corpus.users.iter().zip(users).enumerate() {
        let probes: Vec<(String, String)> = u
            .questions
            .iter()
            .map(|q| (q.text.clone(), q.lang.clone()))
            .chain(
                corpus.users[(i + 1) % corpus.users.len()]
                    .facts
                    .iter()
                    .map(|f| (f.text.clone(), f.lang.clone())),
            )
            .collect();
        for (n, (text, lang)) in probes.iter().enumerate() {
            let got = retrieve(db, loaded.scope, embedder, text, lang, Method::Hybrid).await?;
            let foreign = owners(db, &got)
                .await?
                .into_iter()
                .filter(|o| *o != loaded.scope.user_id)
                .count();
            report.checked_results += got.len();
            report.foreign_results += foreign;
            if n >= u.questions.len() {
                report.probes_with_other_users_words += 1;
            }
        }
    }
    Ok(report)
}

/// Forgets a quarter of the facts, then checks they are gone everywhere and not learned again.
pub async fn forgetting(
    db: &Db,
    corpus: &Corpus,
    users: &[Loaded],
    embedder: Option<&dyn Embedder>,
) -> anyhow::Result<Forgetting> {
    let mut report = Forgetting::default();
    for (u, loaded) in corpus.users.iter().zip(users) {
        let forgotten: HashSet<usize> = (0..u.facts.len()).filter(|i| i % 4 == 0).collect();
        let mut tx = db.scoped(loaded.scope).await?;
        for i in &forgotten {
            forget::forget_item(&mut tx, loaded.fact_ids[*i]).await?;
        }
        tx.commit().await.map_err(db_err)?;
        report.forgotten += forgotten.len();

        for q in &u.questions {
            let Gold::Fact(i) = q.gold else { continue };
            if !forgotten.contains(&i) {
                continue;
            }
            let id = loaded.fact_ids[i];
            for method in Method::all(embedder.is_some()) {
                let got = retrieve(db, loaded.scope, embedder, &q.text, &q.lang, method).await?;
                report.searches += 1;
                report.returned_after_forget += got.iter().filter(|g| g.id == id).count();
            }
        }
        for i in &forgotten {
            let id = loaded.fact_ids[*i];
            let rows: i64 = sqlx::query_scalar(
                "SELECT (SELECT count(*) FROM memory_items WHERE id = $1 OR previous_id = $1)
                      + (SELECT count(*) FROM embeddings WHERE target_id = $1)
                      + (SELECT count(*) FROM memory_mentions WHERE memory_id = $1)",
            )
            .bind(id)
            .fetch_one(db.system())
            .await?;
            report.rows_left += rows.max(0) as usize;
            // The agent hears it again from elsewhere: it must not come back.
            let mut tx = db.scoped(loaded.scope).await?;
            let again = store::remember(
                &mut tx,
                loaded.scope,
                NewMemory {
                    layer: "semantic".into(),
                    content: u.facts[*i].text.clone(),
                    status: "inferred".into(),
                    author: "agent".into(),
                    ..Default::default()
                },
            )
            .await?;
            tx.commit().await.map_err(db_err)?;
            if !matches!(again, Remembered::Forgotten) {
                report.relearned += 1;
            }
        }
    }
    Ok(report)
}

/// Routes each user's conversation message by message; returns pairwise P/R/F1, accuracy after
/// mapping each context to its majority topic, and the number of contexts created.
async fn route_conversation(
    db: &Db,
    scope: Scope,
    workspace: Uuid,
    u: &UserCorpus,
    embedder: Option<&dyn Embedder>,
) -> anyhow::Result<(Vec<Uuid>, usize)> {
    let pool = db.system();
    let conversation = Uuid::now_v7();
    let agent: Uuid = sqlx::query_scalar("SELECT id FROM agents WHERE owner_user_id = $1")
        .bind(scope.user_id)
        .fetch_one(pool)
        .await?;
    sqlx::query(
        "INSERT INTO conversations (id, tenant_id, workspace_id, user_id, agent_id) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(conversation)
    .bind(scope.tenant_id)
    .bind(workspace)
    .bind(scope.user_id)
    .bind(agent)
    .execute(pool)
    .await?;
    let mut assigned = Vec::new();
    let mut created = 0;
    for turn in &u.conversation {
        let message = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO messages (id, tenant_id, conversation_id, user_id, role, content)
             VALUES ($1, $2, $3, $4, 'user', $5)",
        )
        .bind(message)
        .bind(scope.tenant_id)
        .bind(conversation)
        .bind(scope.user_id)
        .bind(&turn.text)
        .execute(pool)
        .await?;
        let mut tx = db.scoped(scope).await?;
        let routed = router::route(
            &mut tx,
            scope,
            embedder,
            None,
            &RouteInput {
                message_id: message,
                conversation_id: conversation,
                text: turn.text.clone(),
                explicit_context: None,
                consequential: false,
                ..Default::default()
            },
        )
        .await?;
        tx.commit().await.map_err(db_err)?;
        if routed.created {
            created += 1;
        }
        assigned.push(routed.context_id);
        // The worker embeds new and changed contexts shortly after; the evaluation does it at once.
        embed_all(db, scope, embedder).await?;
    }
    Ok((assigned, created))
}

fn majority_accuracy(assigned: &[Uuid], truth: &[String]) -> f64 {
    let mut by_context: HashMap<Uuid, HashMap<&str, usize>> = HashMap::new();
    for (c, t) in assigned.iter().zip(truth) {
        *by_context.entry(*c).or_default().entry(t.as_str()).or_default() += 1;
    }
    let correct: usize = by_context
        .values()
        .map(|m| m.values().copied().max().unwrap_or(0))
        .sum();
    if truth.is_empty() {
        0.0
    } else {
        correct as f64 / truth.len() as f64
    }
}

/// The router with the thresholds currently stored in the evaluation database, on fresh users.
pub async fn router_eval(
    db: &Db,
    corpus: &Corpus,
    embedder: Option<&dyn Embedder>,
) -> anyhow::Result<RouterResult> {
    let tenant = Uuid::now_v7();
    let (mut p, mut r, mut f, mut acc) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let (mut messages, mut created) = (0, 0);
    for (n, u) in corpus.users.iter().enumerate() {
        let (scope, ws) = seed_user(db, tenant, &u.lang, 1000 + n).await?;
        let (assigned, c) = route_conversation(db, scope, ws, u, embedder).await?;
        let truth: Vec<String> = u.conversation.iter().map(|t| t.topic.clone()).collect();
        let (pp, rr, ff) = pairwise_f1(&assigned, &truth);
        p.push(pp);
        r.push(rr);
        f.push(ff);
        acc.push(majority_accuracy(&assigned, &truth));
        messages += assigned.len();
        created += c;
    }
    let mut tx = db.system().begin().await?;
    let th = router::thresholds(&mut tx, embedder.map(|e| e.model())).await?;
    tx.commit().await?;
    Ok(RouterResult {
        thresholds: th,
        users: corpus.users.len(),
        messages,
        true_topics_per_user: corpus.users.first().map_or(0, |u| {
            let mut t: Vec<&str> = u.conversation.iter().map(|c| c.topic.as_str()).collect();
            t.sort_unstable();
            t.dedup();
            t.len()
        }),
        contexts_created: created,
        pairwise_precision: mean(&p),
        pairwise_recall: mean(&r),
        pairwise_f1: mean(&f),
        majority_accuracy: mean(&acc),
    })
}

/// Key under which thresholds are stored for this embedder.
pub fn calibration_key(embedder: Option<&dyn Embedder>) -> String {
    embedder.map_or_else(|| "lexical".to_string(), |e| e.model().to_string())
}

async fn set_thresholds(db: &Db, key: &str, th: Option<Thresholds>) -> anyhow::Result<()> {
    let value = th.map(|t| serde_json::json!({ key: t }));
    sqlx::query("UPDATE instance_settings SET router_calibration = $1")
        .bind(value)
        .execute(db.system())
        .await?;
    Ok(())
}

/// Grid search around the defaults for this embedder; the best pairwise F1 wins (ties: the
/// candidate closest to the defaults).
pub async fn calibrate(
    db: &Db,
    corpus: &Corpus,
    embedder: Option<&dyn Embedder>,
) -> anyhow::Result<Calibration> {
    let key = calibration_key(embedder);
    let default = Thresholds::default_for(embedder.map(|e| e.model()));
    set_thresholds(db, &key, None).await?;
    let base = router_eval(db, corpus, embedder).await?;
    let scale = (default.attach - default.new_below).max(0.02);
    let mut best = (base.pairwise_f1, default, 0.0f32);
    let mut tried = 1;
    for da in [-1.0f32, -0.5, 0.0, 0.5, 1.0] {
        for dn in [-1.0f32, -0.5, 0.0, 0.5] {
            for m in [0.5f32, 1.0, 2.0] {
                // `stay` as a share of the way from 0 to `new_below`.
                for st in [0.0f32, 0.5, 1.0] {
                    let new_below = default.new_below + dn * scale;
                    let th = Thresholds {
                        attach: default.attach + da * scale,
                        new_below,
                        margin: default.margin * m,
                        stay: new_below * st,
                    };
                    if th.new_below >= th.attach || th.new_below < 0.0 || th == default {
                        continue;
                    }
                    set_thresholds(db, &key, Some(th)).await?;
                    let r = router_eval(db, corpus, embedder).await?;
                    tried += 1;
                    let stay_shift = if default.new_below > 0.0 {
                        (th.stay - default.stay).abs() / default.new_below
                    } else {
                        st
                    };
                    let distance = da.abs() + dn.abs() + (m - 1.0).abs() + stay_shift;
                    if r.pairwise_f1 > best.0 + 1e-9
                        || ((r.pairwise_f1 - best.0).abs() <= 1e-9 && distance < best.2)
                    {
                        best = (r.pairwise_f1, th, distance);
                    }
                }
            }
        }
    }
    set_thresholds(db, &key, None).await?;
    Ok(Calibration {
        key,
        default,
        default_f1: base.pairwise_f1,
        best: best.1,
        best_f1: best.0,
        candidates_tried: tried,
    })
}

/// Peak memory of this process and size of the evaluation database.
pub async fn resources(db: &Db) -> Resources {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let kb = |key: &str| {
        status
            .lines()
            .find(|l| l.starts_with(key))
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|v| v.parse::<u64>().ok())
    };
    let size: Option<i64> = sqlx::query_scalar("SELECT pg_database_size(current_database())")
        .fetch_one(db.system())
        .await
        .ok();
    Resources {
        peak_rss_mb: kb("VmHWM:").map(|k| k as f64 / 1024.0),
        database_size_mb: size.map(|b| b as f64 / 1_048_576.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn got(id: u128) -> Got {
        Got {
            kind: HitKind::Memory,
            id: Uuid::from_u128(id),
            content: String::new(),
        }
    }

    #[test]
    fn fusion_rewards_agreement() {
        let fused = rrf(&[vec![got(1), got(2)], vec![got(2), got(3)]]);
        assert_eq!(fused[0].id, Uuid::from_u128(2));
        assert_eq!(fused.len(), 3);
    }

    #[test]
    fn accuracy_maps_contexts_to_their_majority_topic() {
        let (a, b) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let truth: Vec<String> = ["x", "x", "y", "y"].map(String::from).to_vec();
        assert!((majority_accuracy(&[a, a, b, b], &truth) - 1.0).abs() < 1e-9);
        assert!((majority_accuracy(&[a, a, a, a], &truth) - 0.5).abs() < 1e-9);
    }
}

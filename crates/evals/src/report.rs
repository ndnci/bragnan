//! The evaluation report: JSON for tools, Markdown for people. Every figure is measured in the run
//! that produced the report; the environment and parameters are recorded with it.

use std::fmt::Write as _;

use bragnan_memory::router::Thresholds;
use serde::Serialize;

#[derive(Debug, Clone, Default, Serialize)]
pub struct SliceMetrics {
    pub questions: usize,
    pub recall_at_1: f64,
    pub recall_at_5: f64,
    pub mrr: f64,
    pub ndcg_at_10: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct StrategyResult {
    pub strategy: String,
    pub overall: SliceMetrics,
    pub same_language_facts: SliceMetrics,
    pub cross_lingual_facts: SliceMetrics,
    pub document_passages: SliceMetrics,
    pub latency_ms_p50: f64,
    pub latency_ms_p95: f64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Isolation {
    pub checked_results: usize,
    /// Results that belong to another user. Must be 0.
    pub foreign_results: usize,
    /// Searches made with another user's exact words.
    pub probes_with_other_users_words: usize,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Forgetting {
    pub forgotten: usize,
    pub searches: usize,
    /// Forgotten items still returned by a search. Must be 0.
    pub returned_after_forget: usize,
    /// Rows (versions, vectors, mentions) left for forgotten items. Must be 0.
    pub rows_left: usize,
    /// Forgotten statements learned again when heard from elsewhere. Must be 0.
    pub relearned: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct RouterResult {
    pub thresholds: Thresholds,
    pub users: usize,
    pub messages: usize,
    pub true_topics_per_user: usize,
    pub contexts_created: usize,
    pub pairwise_precision: f64,
    pub pairwise_recall: f64,
    pub pairwise_f1: f64,
    pub majority_accuracy: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Calibration {
    /// `instance_settings.router_calibration` key: the embedding model, or `lexical`.
    pub key: String,
    pub default: Thresholds,
    pub default_f1: f64,
    pub best: Thresholds,
    pub best_f1: f64,
    pub candidates_tried: usize,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Resources {
    /// Peak resident memory of the evaluation process (Linux only).
    pub peak_rss_mb: Option<f64>,
    pub database_size_mb: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Environment {
    pub bragnan_version: String,
    pub os: String,
    pub arch: String,
    pub cpu: Option<String>,
    pub cpu_threads: usize,
    pub memory_total_mb: Option<u64>,
    pub postgres: Option<String>,
}

impl Environment {
    pub fn detect(postgres: Option<String>) -> Self {
        let cpuinfo = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
        let meminfo = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
        Self {
            bragnan_version: env!("CARGO_PKG_VERSION").into(),
            os: std::env::consts::OS.into(),
            arch: std::env::consts::ARCH.into(),
            cpu: cpuinfo
                .lines()
                .find(|l| l.starts_with("model name"))
                .and_then(|l| l.split_once(':'))
                .map(|(_, v)| v.trim().to_string()),
            cpu_threads: std::thread::available_parallelism().map_or(1, usize::from),
            memory_total_mb: meminfo
                .lines()
                .find(|l| l.starts_with("MemTotal:"))
                .and_then(|l| l.split_whitespace().nth(1))
                .and_then(|v| v.parse::<u64>().ok())
                .map(|kb| kb / 1024),
            postgres,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Dataset {
    pub seed: u64,
    pub users: usize,
    pub languages: Vec<String>,
    pub facts: usize,
    pub distractors: usize,
    pub documents: usize,
    pub questions: usize,
    pub cross_lingual_questions: usize,
    pub conversation_messages: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    #[serde(with = "time::serde::rfc3339")]
    pub started_at: time::OffsetDateTime,
    pub duration_s: f64,
    pub environment: Environment,
    pub dataset: Dataset,
    /// The embedding model, or none (words only).
    pub embedder: Option<String>,
    /// Whether the embedder is a real model; the hashed test embedder is not.
    pub embedder_is_test_double: bool,
    pub retrieval: Vec<StrategyResult>,
    pub isolation: Isolation,
    pub forgetting: Forgetting,
    pub router: RouterResult,
    /// The router on conversations whose topics are close to each other.
    pub router_close: RouterResult,
    pub calibration: Option<Calibration>,
    pub tiering: crate::tiering::TieringResult,
    pub resources: Resources,
}

impl Report {
    /// Hard guarantees: isolation and forgetting must be perfect.
    pub fn guarantees_hold(&self) -> bool {
        self.isolation.foreign_results == 0
            && self.forgetting.returned_after_forget == 0
            && self.forgetting.rows_left == 0
            && self.forgetting.relearned == 0
    }

    pub fn markdown(&self) -> String {
        let mut s = String::new();
        let e = &self.environment;
        let d = &self.dataset;
        let _ = writeln!(s, "# Bragnan evaluation\n");
        let _ = writeln!(
            s,
            "Run {} · {:.1} s · Bragnan {} · {} {} · {} ({} threads) · {} MB RAM · {}\n",
            self.started_at.date(),
            self.duration_s,
            e.bragnan_version,
            e.os,
            e.arch,
            e.cpu.as_deref().unwrap_or("unknown CPU"),
            e.cpu_threads,
            e.memory_total_mb.map_or("?".into(), |m| m.to_string()),
            e.postgres.as_deref().unwrap_or("PostgreSQL ?"),
        );
        let _ = writeln!(
            s,
            "Dataset: seed {}, {} users ({}), {} facts, {} distractors, {} documents, {} questions \
             ({} cross-lingual), {} conversation messages. Synthetic and reproducible: the same seed \
             gives the same data.\n",
            d.seed,
            d.users,
            d.languages.join(", "),
            d.facts,
            d.distractors,
            d.documents,
            d.questions,
            d.cross_lingual_questions,
            d.conversation_messages
        );
        let _ = writeln!(
            s,
            "Embeddings: {}{}\n",
            self.embedder.as_deref().unwrap_or("none (words only)"),
            if self.embedder_is_test_double {
                " — a hashed bag-of-words **test double**, not a language model: vector and \
                 cross-lingual figures say nothing about a real model"
            } else {
                ""
            }
        );
        let _ = writeln!(s, "## Retrieval\n");
        let _ = writeln!(
            s,
            "| Strategy | R@1 | R@5 | MRR | nDCG@10 | R@5 same language | R@5 cross-lingual | R@5 documents | p50 ms | p95 ms |"
        );
        let _ = writeln!(s, "|---|---|---|---|---|---|---|---|---|---|");
        for r in &self.retrieval {
            let _ = writeln!(
                s,
                "| {} | {:.3} | {:.3} | {:.3} | {:.3} | {:.3} | {:.3} | {:.3} | {:.1} | {:.1} |",
                r.strategy,
                r.overall.recall_at_1,
                r.overall.recall_at_5,
                r.overall.mrr,
                r.overall.ndcg_at_10,
                r.same_language_facts.recall_at_5,
                r.cross_lingual_facts.recall_at_5,
                r.document_passages.recall_at_5,
                r.latency_ms_p50,
                r.latency_ms_p95
            );
        }
        let i = &self.isolation;
        let f = &self.forgetting;
        let _ = writeln!(s, "\n## Guarantees\n");
        let _ = writeln!(
            s,
            "- Isolation: {} results checked ({} searches with another user's exact words), **{} belonged to another user**.",
            i.checked_results, i.probes_with_other_users_words, i.foreign_results
        );
        let _ = writeln!(
            s,
            "- Forgetting: {} facts forgotten; {} searches afterwards returned them **{}** times; **{}** rows left; **{}** learned again.",
            f.forgotten, f.searches, f.returned_after_forget, f.rows_left, f.relearned
        );
        let r = &self.router;
        let _ = writeln!(s, "\n## Context router\n");
        let _ = writeln!(
            s,
            "{} users, {} messages, {} true topics each: {} contexts created. Pairwise precision {:.3}, \
             recall {:.3}, F1 {:.3}; accuracy after mapping each context to its main topic {:.3}. \
             Thresholds: attach {:.3}, new below {:.3}, margin {:.3}, stay {:.3}.",
            r.users,
            r.messages,
            r.true_topics_per_user,
            r.contexts_created,
            r.pairwise_precision,
            r.pairwise_recall,
            r.pairwise_f1,
            r.majority_accuracy,
            r.thresholds.attach,
            r.thresholds.new_below,
            r.thresholds.margin,
            r.thresholds.stay
        );
        let r = &self.router_close;
        let _ = writeln!(
            s,
            "\nWith close topics (another room, another sport, another file for the bank): {} messages, \
             {} true topics each, {} contexts created. Pairwise precision {:.3}, recall {:.3}, F1 {:.3}; \
             accuracy {:.3}.",
            r.messages,
            r.true_topics_per_user,
            r.contexts_created,
            r.pairwise_precision,
            r.pairwise_recall,
            r.pairwise_f1,
            r.majority_accuracy
        );
        if let Some(c) = &self.calibration {
            let _ = writeln!(
                s,
                "\nCalibration for `{}` ({} candidates): default F1 {:.3} → best F1 {:.3} with attach {:.3}, \
                 new below {:.3}, margin {:.3}, stay {:.3}.",
                c.key,
                c.candidates_tried,
                c.default_f1,
                c.best_f1,
                c.best.attach,
                c.best.new_below,
                c.best.margin,
                c.best.stay
            );
        }
        let t = &self.tiering;
        let _ = writeln!(s, "\n## Light or main model\n");
        let _ = writeln!(
            s,
            "{} hand-labelled requests. The light model takes {:.0}% of simple requests (the possible \
             saving); {:.0}% of action requests and {:.0}% of complex ones go to it first (each costs \
             an escalation; the light model can never act).\n",
            t.requests,
            t.simple_light_share * 100.0,
            t.action_light_share * 100.0,
            t.complex_light_share * 100.0
        );
        let _ = writeln!(
            s,
            "| Language | Simple → light | Action → light | Complex → light |"
        );
        let _ = writeln!(s, "|---|---|---|---|");
        for l in &t.per_language {
            let _ = writeln!(
                s,
                "| {} | {}/{} | {}/{} | {}/{} |",
                l.language,
                l.simple_to_light,
                l.simple,
                l.action_to_light,
                l.action,
                l.complex_to_light,
                l.complex
            );
        }
        if !t.misrouted.is_empty() {
            let _ = writeln!(s, "\nRouted against the label:\n");
            for (lang, need, reason, text) in &t.misrouted {
                let _ = writeln!(s, "- {lang}, {need}, rule `{reason}`: {text}");
            }
        }
        let res = &self.resources;
        let _ = writeln!(
            s,
            "\n## Resources\n\nPeak memory of the evaluation process: {}. Evaluation database: {}.",
            res.peak_rss_mb
                .map_or("not measured".into(), |m| format!("{m:.0} MB")),
            res.database_size_mb
                .map_or("not measured".into(), |m| format!("{m:.1} MB")),
        );
        let _ = writeln!(
            s,
            "\nNot measured here: answer quality, hallucinations and task success need a real model; \
             they belong to provider contract tests run with authorised keys and budgets."
        );
        s
    }
}

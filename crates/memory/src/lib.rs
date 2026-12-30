//! Memory, contexts and retrieval (§8 of the specification, ADR-0011).
//!
//! - [`router`] decides which context (topic, project...) a message belongs to: deterministic
//!   rules first, then hybrid search over contexts, and a new context when nothing links reliably.
//! - [`store`] keeps memory items with provenance, validity, confidence, confirmation and versions;
//!   contradictions are versioned or flagged, never silently overwritten.
//! - [`ingest`], [`extract`] and [`chunking`] turn documents into cited chunks; [`embed`] computes
//!   vectors (local, provider or off) with a cache by content hash and model version;
//!   [`local_models`] installs the local ones.
//! - [`search`] is the hybrid retrieval: full-text search with language configuration, vector
//!   search, reciprocal rank fusion, recency/importance/confidence, MMR and token budgets.
//! - [`forget`] removes an item or a source and everything derived from it.
//!
//! Every query runs in the caller's scoped transaction: row-level security filters by tenant,
//! owner and sharing before any ranking happens.

pub mod chunking;
pub mod contexts;
pub mod corrections;
pub mod embed;
pub mod export;
pub mod extract;
pub mod finds;
pub mod forget;
pub mod graph;
pub mod ingest;
pub mod knowledge;
pub mod lang;
pub mod local_models;
pub mod office;
pub mod pages;
pub mod people;
pub mod router;
pub mod search;
pub mod store;
pub mod tidy;

use sha2::{Digest, Sha256};

/// Hex sha256.
pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Normalized form used to detect duplicates: lowercase, single spaces, no trailing punctuation.
pub fn normalize(text: &str) -> String {
    let lower = text.to_lowercase();
    let words: Vec<&str> = lower.split_whitespace().collect();
    words
        .join(" ")
        .trim_end_matches(['.', '!', '?', ';', ',', '。'])
        .to_string()
}

/// Rough token estimate (characters / 4), the same rule as usage estimation.
pub fn estimate_tokens(text: &str) -> usize {
    text.chars().count().div_ceil(4).max(1)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn normalize_ignores_case_spacing_and_final_punctuation() {
        assert_eq!(normalize("  My  sister is  Anna. "), "my sister is anna");
        assert_eq!(normalize("my sister is anna"), normalize("My sister is Anna!"));
    }
}

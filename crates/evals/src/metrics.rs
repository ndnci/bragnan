//! Retrieval and clustering metrics. Relevance is binary: a ranked list is a slice of booleans,
//! `true` where the result is relevant.

/// Whether a relevant result appears in the first `k` (one relevant item per question).
pub fn recall_at(ranked: &[bool], k: usize) -> f64 {
    if ranked.iter().take(k).any(|r| *r) {
        1.0
    } else {
        0.0
    }
}

/// Reciprocal rank of the first relevant result (0 when none).
pub fn reciprocal_rank(ranked: &[bool]) -> f64 {
    ranked
        .iter()
        .position(|r| *r)
        .map_or(0.0, |i| 1.0 / (i as f64 + 1.0))
}

/// nDCG@k with binary gains, normalised by the ideal ranking of the relevant results found in
/// the list (at least one, so a question with no relevant result scores 0).
pub fn ndcg_at(ranked: &[bool], k: usize) -> f64 {
    let dcg: f64 = ranked
        .iter()
        .take(k)
        .enumerate()
        .filter(|(_, r)| **r)
        .map(|(i, _)| 1.0 / ((i as f64) + 2.0).log2())
        .sum();
    let relevant = ranked.iter().filter(|r| **r).count().max(1).min(k);
    let ideal: f64 = (0..relevant).map(|i| 1.0 / ((i as f64) + 2.0).log2()).sum();
    if ideal == 0.0 { 0.0 } else { dcg / ideal }
}

pub fn mean(values: &[f64]) -> f64 {
    if values.is_empty() {
        0.0
    } else {
        values.iter().sum::<f64>() / values.len() as f64
    }
}

/// The `p`-th percentile (0–100) by nearest rank.
pub fn percentile(values: &[f64], p: f64) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    let rank = ((p / 100.0) * v.len() as f64).ceil() as usize;
    v[rank.clamp(1, v.len()) - 1]
}

/// Pairwise precision, recall and F1 of a clustering against the truth: over all pairs of
/// items, "same predicted cluster" against "same true cluster".
pub fn pairwise_f1<A: PartialEq, B: PartialEq>(predicted: &[A], truth: &[B]) -> (f64, f64, f64) {
    let n = predicted.len().min(truth.len());
    let (mut tp, mut fp, mut fn_) = (0u64, 0u64, 0u64);
    for i in 0..n {
        for j in (i + 1)..n {
            let same_pred = predicted[i] == predicted[j];
            let same_true = truth[i] == truth[j];
            match (same_pred, same_true) {
                (true, true) => tp += 1,
                (true, false) => fp += 1,
                (false, true) => fn_ += 1,
                (false, false) => {}
            }
        }
    }
    let p = if tp + fp == 0 {
        1.0
    } else {
        tp as f64 / (tp + fp) as f64
    };
    let r = if tp + fn_ == 0 {
        1.0
    } else {
        tp as f64 / (tp + fn_) as f64
    };
    let f = if p + r == 0.0 { 0.0 } else { 2.0 * p * r / (p + r) };
    (p, r, f)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn rank_metrics() {
        let hit_second = [false, true, false];
        assert!(close(recall_at(&hit_second, 1), 0.0));
        assert!(close(recall_at(&hit_second, 2), 1.0));
        assert!(close(reciprocal_rank(&hit_second), 0.5));
        assert!(close(ndcg_at(&hit_second, 3), 1.0 / 3f64.log2()));
        assert!(close(ndcg_at(&[true, false], 3), 1.0));
        assert!(close(ndcg_at(&[false, false], 3), 0.0));
        assert!(close(reciprocal_rank(&[]), 0.0));
    }

    #[test]
    fn percentiles_by_nearest_rank() {
        let v = [5.0, 1.0, 3.0, 2.0, 4.0];
        assert!(close(percentile(&v, 50.0), 3.0));
        assert!(close(percentile(&v, 95.0), 5.0));
        assert!(close(percentile(&[], 50.0), 0.0));
    }

    #[test]
    fn pairwise_clustering() {
        // Perfect, up to renaming.
        let (p, r, f) = pairwise_f1(&[1, 1, 2, 2], &["a", "a", "b", "b"]);
        assert!(close(p, 1.0) && close(r, 1.0) && close(f, 1.0));
        // Everything in one cluster: full recall, low precision.
        let (p, r, _) = pairwise_f1(&[1, 1, 1, 1], &["a", "a", "b", "b"]);
        assert!(close(r, 1.0));
        assert!(close(p, 2.0 / 6.0));
        // Every message alone: perfect precision (no pairs), no recall.
        let (_, r, _) = pairwise_f1(&[1, 2, 3, 4], &["a", "a", "b", "b"]);
        assert!(close(r, 0.0));
    }
}

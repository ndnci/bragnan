//! How long each kind of job usually takes at most (`contracts/server-work.json`): past twice that, the
//! people who run the server are told (ADR-0124).

use std::{collections::BTreeMap, sync::LazyLock};

#[derive(Default, serde::Deserialize)]
struct Contract {
    waiting: u32,
    kinds: BTreeMap<String, u32>,
}

static EXPECTED: LazyLock<Contract> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contracts/server-work.json")).unwrap_or_default()
});

/// In seconds; `None` for a kind without a line.
pub fn expected_secs(kind: &str) -> Option<u32> {
    EXPECTED.kinds.get(kind).copied()
}

/// Every kind with a line.
pub fn kinds() -> impl Iterator<Item = &'static str> {
    EXPECTED.kinds.keys().map(String::as_str)
}

/// How long something ready may wait for a place to run before it is told, in seconds.
pub fn waiting_secs() -> u32 {
    EXPECTED.waiting
}

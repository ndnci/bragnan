//! Every kind of job says how long it usually takes and what it is called (ADR-0124): one without its
//! line would run for ever without anybody being told, under a name nobody reads.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{collections::BTreeSet, fs, path::Path};

/// What stands between the first quotes after each `mark`, when it reads as the kind of a job.
fn kinds_in(text: &str, mark: &str, found: &mut BTreeSet<String>) {
    for (at, _) in text.match_indices(mark) {
        let after = text[at + mark.len()..].trim_start();
        if let Some(kind) = after.strip_prefix('"').and_then(|t| t.split('"').next())
            && kind.contains('.')
        {
            found.insert(kind.to_owned());
        }
    }
}

fn read(folder: &Path, found: &mut BTreeSet<String>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            read(&path, found);
        } else if path.extension().is_some_and(|e| e == "rs") {
            let text = fs::read_to_string(&path).unwrap();
            kinds_in(&text, "KIND: &str =", found);
            kinds_in(&text, "fn kind(&self) -> &'static str {", found);
        }
    }
}

#[test]
fn every_kind_of_job_has_its_usual_time_and_its_name() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut jobs = BTreeSet::new();
    for one in fs::read_dir(crates).unwrap() {
        let sources = one.unwrap().path().join("src");
        if sources.is_dir() {
            read(&sources, &mut jobs);
        }
    }
    assert!(
        jobs.len() > 30,
        "the kinds are no longer found in the sources: {jobs:?}"
    );

    let timed: BTreeSet<String> = bragnan_queue::kinds().map(str::to_owned).collect();
    let missing: Vec<_> = jobs.difference(&timed).collect();
    assert!(
        missing.is_empty(),
        "no line in contracts/server-work.json for {missing:?}"
    );
    // What is not a job: done by the manager, a browser, and a request that is a deep research.
    let gone: Vec<_> = timed
        .difference(&jobs)
        .filter(|k| !k.starts_with("manager.") && !matches!(k.as_str(), "browser" | "agent.research"))
        .collect();
    assert!(gone.is_empty(), "contracts/server-work.json still has {gone:?}");
}

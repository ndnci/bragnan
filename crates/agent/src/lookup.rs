//! What the assistant looks up by words in the tables it knows Bragnan by: its features, the settings of a
//! person, those of the instance. One way to compare, so that the same words find the same things. Words miss what is
//! said in others: where the instance has an embedder, what means the same is found too ([`by_meaning`]).

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use bragnan_memory::embed::{EmbedKind, Embedder, cosine};

/// Words a request is full of and that name nothing: they would find everything.
const EMPTY: &[&str] = &[
    "and",
    "any",
    "are",
    "bragnan",
    "can",
    "change",
    "disable",
    "enable",
    "everybody",
    "everyone",
    "for",
    "from",
    "has",
    "have",
    "how",
    "instance",
    "its",
    "not",
    "off",
    "option",
    "setting",
    "that",
    "the",
    "them",
    "this",
    "turn",
    "value",
    "what",
    "who",
    "with",
    "you",
    "your",
];

/// Names of two letters: every other word that short says nothing.
const SHORT: [&str; 2] = ["ip", "ai"];

/// The words of a query worth comparing, small and without their ending: "calendars" finds "calendar", and
/// "blocking" finds "blocked".
fn words(query: &str) -> Vec<String> {
    query
        .split(|c: char| !c.is_alphanumeric())
        .map(str::to_lowercase)
        .filter(|w| w.chars().count() > 2 || SHORT.contains(&w.as_str()))
        .map(|w| w.strip_suffix('s').map_or(w.clone(), str::to_owned))
        .filter(|w| !EMPTY.contains(&w.as_str()))
        .map(|w| {
            ["ing", "ed"]
                .into_iter()
                .find_map(|end| w.strip_suffix(end).filter(|stem| stem.chars().count() > 3))
                .map_or(w.clone(), str::to_owned)
        })
        .collect()
}

/// Whether `text` says `word`: at the beginning of one of its words or inside it, but whole when it is a short one.
fn says(text: &str, word: &str) -> bool {
    if SHORT.contains(&word) {
        return text.split(|c: char| !c.is_alphanumeric()).any(|w| w == word);
    }
    text.contains(word)
}

/// Whether the query names something. Without it, the whole table is wanted.
pub fn names_something(query: &str) -> bool {
    !words(query).is_empty()
}

/// The things that `query` names, best first, `most` at most, each with how well it fits. A word of the
/// `name` counts more than one of what is said `about` it. What fits less than half as well as the best is
/// left out: a long list hides the one that was looked for.
pub fn best<T: Copy>(
    things: impl IntoIterator<Item = T>,
    query: &str,
    most: usize,
    text: impl Fn(T) -> (String, String),
) -> Vec<(usize, T)> {
    let words = words(query);
    let mut found: Vec<(usize, T)> = things
        .into_iter()
        .map(|t| {
            let (name, about) = text(t);
            let (name, about) = (name.to_lowercase(), about.to_lowercase());
            let score = words
                .iter()
                .map(|w| 3 * usize::from(says(&name, w)) + usize::from(says(&about, w)))
                .sum();
            (score, t)
        })
        .filter(|(n, _)| *n > 0)
        .collect();
    found.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
    let least = found.first().map_or(0, |(n, _)| n.div_ceil(2));
    found.retain(|(n, _)| *n >= least);
    found.truncate(most);
    found
}

/// How many things are added because they mean the same.
const CLOSEST: usize = 3;
/// The first time, everything is read by the embedder. What is not ready by then is for the next time.
const PATIENCE: Duration = Duration::from_secs(5);

type Vectors = HashMap<(String, String), Arc<Vec<f32>>>;

/// What was read, for each embedder: these texts are part of the program.
static READ: LazyLock<Mutex<Vectors>> = LazyLock::new(Mutex::default);

/// The positions of the `texts` whose meaning is the closest to `query`, best first. None when there is no embedder,
/// or when it fails or takes too long: the words still count.
pub async fn by_meaning(embedder: Option<&dyn Embedder>, query: &str, texts: &[String]) -> Vec<usize> {
    match embedder {
        Some(e) if names_something(query) => tokio::time::timeout(PATIENCE, closest(e, query, texts))
            .await
            .ok()
            .flatten()
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

async fn closest(e: &dyn Embedder, query: &str, texts: &[String]) -> Option<Vec<usize>> {
    let key = |text: &String| (e.model().to_owned(), text.clone());
    let missing: Vec<String> = {
        let read = READ.lock().ok()?;
        texts
            .iter()
            .filter(|t| !read.contains_key(&key(t)))
            .cloned()
            .collect()
    };
    for batch in missing.chunks(e.max_batch().max(1)) {
        let vectors = e.embed(batch.to_vec(), EmbedKind::Passage).await.ok()?;
        let mut read = READ.lock().ok()?;
        for (text, vector) in batch.iter().zip(vectors) {
            read.insert(key(text), Arc::new(vector));
        }
    }
    let asked = e
        .embed(vec![query.to_owned()], EmbedKind::Query)
        .await
        .ok()?
        .pop()?;
    let read = READ.lock().ok()?;
    let mut near: Vec<(usize, f32)> = texts
        .iter()
        .enumerate()
        .filter_map(|(at, text)| Some((at, cosine(&asked, read.get(&key(text))?))))
        .collect();
    near.sort_by(|a, b| b.1.total_cmp(&a.1));
    Some(near.into_iter().take(CLOSEST).map(|(at, _)| at).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const THINGS: [(&str, &str); 3] = [
        ("Trash", "Days a deleted file stays."),
        ("Largest file", "The size of one file, in megabytes."),
        ("Calendar", "Events of the person."),
    ];

    fn found(query: &str) -> Vec<&'static str> {
        best(THINGS, query, 8, |(n, a)| (n.into(), a.into()))
            .into_iter()
            .map(|(_, (n, _))| n)
            .collect()
    }

    #[test]
    fn the_best_comes_first_and_what_barely_fits_is_left_out() {
        assert_eq!(found("largest file size"), ["Largest file"]);
        assert_eq!(found("file"), ["Largest file"]);
        assert_eq!(found("deleted files"), ["Largest file", "Trash"]);
        assert_eq!(found("my Calendars"), ["Calendar"]);
        assert_eq!(found("deleting"), ["Trash"]);
    }

    #[test]
    fn a_name_of_two_letters_is_found_whole() {
        assert_eq!(words("my IP is on"), ["ip"]);
        assert!(says("the ip address", "ip") && !says("a recipe to equip", "ip"));
    }

    #[test]
    fn words_that_name_nothing_find_nothing() {
        assert!(found("change the setting for everyone").is_empty());
        assert!(!names_something("change the setting") && names_something("trash"));
        assert!(found("giraffe").is_empty());
    }
}

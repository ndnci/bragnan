//! What the assistant looks up by words in the tables it knows Bragnan by: its features, the settings of a
//! person, those of the instance. One way to compare, so that the same words find the same things.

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

/// The words of a query worth comparing, small and in the singular: "calendars" finds "calendar".
fn words(query: &str) -> Vec<String> {
    query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() > 2)
        .map(str::to_lowercase)
        .map(|w| w.strip_suffix('s').map_or(w.clone(), str::to_owned))
        .filter(|w| !EMPTY.contains(&w.as_str()))
        .collect()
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
                .map(|w| 3 * usize::from(name.contains(w)) + usize::from(about.contains(w)))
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
    }

    #[test]
    fn words_that_name_nothing_find_nothing() {
        assert!(found("change the setting for everyone").is_empty());
        assert!(!names_something("change the setting") && names_something("trash"));
        assert!(found("giraffe").is_empty());
    }
}

//! Many assistants keep a conversation as a tree: a question asked otherwise or an answer made again starts
//! another way. The way shown last is the conversation, and what is on the others is counted.

use std::collections::{HashMap, HashSet};

use serde_json::Value;
use time::OffsetDateTime;

pub struct Node<'a> {
    pub id: String,
    pub parent: Option<String>,
    pub at: Option<OffsetDateTime>,
    pub value: &'a Value,
}

/// The messages of the way shown last, in order, and how many are on the others. `shown` is the message the
/// other assistant says is the last one; without it, the newest one that nothing follows. A list where no
/// message says what it follows is taken in its order.
pub fn way<'a, 'b>(nodes: &'b [Node<'a>], shown: Option<&str>) -> (Vec<&'b Node<'a>>, usize) {
    let by_id: HashMap<&str, &Node> = nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let parent = |n: &Node| {
        n.parent
            .as_deref()
            .and_then(|p| by_id.get(p).copied())
            .filter(|p| p.id != n.id)
    };
    if !nodes.iter().any(|n| parent(n).is_some()) {
        return (nodes.iter().collect(), 0);
    }
    let last = shown.and_then(|s| by_id.get(s).copied()).or_else(|| {
        let followed: HashSet<&str> = nodes
            .iter()
            .filter_map(|n| parent(n))
            .map(|p| p.id.as_str())
            .collect();
        nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| !followed.contains(n.id.as_str()))
            .max_by_key(|(i, n)| (n.at, *i))
            .map(|(_, n)| n)
    });
    let mut out: Vec<&Node> = Vec::new();
    let mut on = HashSet::new();
    let mut at = last;
    while let Some(n) = at.filter(|n| on.insert(n.id.as_str())) {
        out.push(by_id[n.id.as_str()]);
        at = parent(n);
    }
    out.reverse();
    let others = nodes.len() - out.len();
    (out, others)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn nodes<'a>(v: &'a Value, list: &[(&str, &str)]) -> Vec<Node<'a>> {
        list.iter()
            .enumerate()
            .map(|(i, (id, parent))| Node {
                id: (*id).into(),
                parent: Some((*parent).to_owned()).filter(|p| !p.is_empty()),
                at: OffsetDateTime::from_unix_timestamp(i as i64).ok(),
                value: v,
            })
            .collect()
    }

    #[test]
    fn the_way_shown_last_is_the_conversation() {
        let v = Value::Null;
        let ids = |list: &[(&str, &str)], shown| {
            let n = nodes(&v, list);
            let (way, others) = way(&n, shown);
            (
                way.iter().map(|n| n.id.clone()).collect::<Vec<_>>().join(""),
                others,
            )
        };
        let tree = [("a", ""), ("b", "a"), ("c", "b"), ("d", "a"), ("e", "d")];
        assert_eq!(ids(&tree, None), ("ade".into(), 2));
        assert_eq!(ids(&tree, Some("c")), ("abc".into(), 2));
        assert_eq!(ids(&tree, Some("gone")), ("ade".into(), 2));
        // Nothing says what follows what: all of it, in order.
        assert_eq!(
            ids(&[("a", ""), ("b", ""), ("c", "nowhere")], None),
            ("abc".into(), 0)
        );
        // A circle ends.
        assert_eq!(ids(&[("a", "b"), ("b", "a")], Some("a")), ("ba".into(), 0));
    }
}

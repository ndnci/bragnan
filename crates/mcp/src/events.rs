//! What happens at a server (the Events extension, ADR-0166): the events it announces, with what each wants to
//! know, and those that came since it was last asked. Bragnan asks: nothing has to reach it from outside, so that
//! an instance at home, behind a router, follows events like any other.
//!
//! What an event says comes from elsewhere: data, never instructions.

use std::time::Duration;

use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::modern::{self, Field};

pub const EXTENSION: &str = "io.modelcontextprotocol/events";
/// Events of one server that are shown.
pub const MAX_EVENTS: usize = 200;
/// Occurrences asked for at once.
pub const MAX_BATCH: usize = 50;
/// Largest data of one occurrence that is kept.
const MAX_DATA: usize = 64 * 1024;
const MAX_NAME: usize = 200;
/// Longest place in the flow of events a server may give.
const MAX_CURSOR: usize = 16 * 1024;
/// A server is asked at most this often, whatever it says, and at least once a day.
const SOONEST: Duration = Duration::from_secs(60);
const LATEST: Duration = Duration::from_secs(24 * 3600);
/// When it does not say.
const USUAL: Duration = Duration::from_secs(5 * 60);

/// Why an event cannot be followed from Bragnan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = McpEventObstacle)]
pub enum Obstacle {
    /// The server only sends it, to an address on the internet or over a connection that stays open.
    OnlySent,
    /// It wants something no form can ask for.
    Arguments,
}

/// Something that can happen at a server.
#[derive(Debug, Clone, PartialEq, Serialize, utoipa::ToSchema)]
#[schema(as = McpEvent)]
pub struct EventInfo {
    /// As the server names it, such as `incident.created`.
    pub name: String,
    pub description: String,
    /// What it wants to know, such as which project.
    pub fields: Vec<Field>,
    /// Why it cannot start an automation, when it cannot.
    pub obstacle: Option<Obstacle>,
    /// What its arguments must be, whole.
    #[serde(skip)]
    #[schema(ignore)]
    pub schema: Value,
}

impl EventInfo {
    /// Whether these arguments are what the server wants.
    pub fn accepts(&self, arguments: &Value) -> bool {
        accepts(&self.schema, arguments)
    }
}

/// Whether `arguments` are what `schema` describes. A schema that is wrong itself is the server's to judge.
pub fn accepts(schema: &Value, arguments: &Value) -> bool {
    jsonschema::validator_for(schema).map_or(true, |v| v.is_valid(arguments))
}

/// Whether what a server says it can do has events.
pub fn announced(capabilities: &Value) -> bool {
    capabilities["extensions"][EXTENSION].is_object()
}

/// An event of the answer to `events/list`. `None`: not one Bragnan can name, or its marks for headers are wrong.
pub fn event_of(e: &Value) -> Option<EventInfo> {
    let name = e["name"].as_str().filter(|n| is_name(n))?.to_owned();
    let schema = match &e["inputSchema"] {
        Value::Null => serde_json::json!({ "type": "object" }),
        s => s.clone(),
    };
    modern::marked(&schema)?;
    let polled = e["delivery"]
        .as_array()
        .is_some_and(|d| d.iter().any(|m| m.as_str() == Some("poll")));
    let fields = modern::fields_of(&schema);
    let obstacle = match (polled, &fields) {
        (false, _) => Some(Obstacle::OnlySent),
        (true, None) => Some(Obstacle::Arguments),
        (true, Some(_)) => None,
    };
    Some(EventInfo {
        name,
        description: modern::words(&e["description"]).unwrap_or_default(),
        fields: fields.unwrap_or_default(),
        obstacle,
        schema,
    })
}

/// A name an event may have: some words on one line.
pub fn is_name(name: &str) -> bool {
    !name.trim().is_empty() && name.len() <= MAX_NAME && !name.chars().any(char::is_control)
}

/// Something that happened.
#[derive(Debug, Clone, PartialEq)]
pub struct Occurrence {
    /// The same each time the server tells it: it starts something once.
    pub id: String,
    /// When, as the server wrote it.
    pub at: String,
    /// `None` when it is too large to be kept.
    pub data: Option<Value>,
}

/// What came since the last time.
#[derive(Debug, Clone, PartialEq)]
pub struct Batch {
    pub events: Vec<Occurrence>,
    /// Where to go on from. `None`: this event cannot be read again from a place.
    pub cursor: Option<String>,
    /// Some were lost: the server does not keep them that long.
    pub lost: bool,
    /// There are others already.
    pub more: bool,
    /// When to ask again.
    pub wait: Duration,
}

/// The answer to `events/poll`.
pub fn batch_of(result: &Value) -> Option<Batch> {
    let events = result["events"]
        .as_array()?
        .iter()
        .take(MAX_BATCH)
        .filter_map(occurrence_of)
        .collect();
    let cursor = match &result["cursor"] {
        Value::Null => None,
        Value::String(c) if c.len() <= MAX_CURSOR => Some(c.clone()),
        _ => return None,
    };
    let wait = result["nextPollMs"]
        .as_u64()
        .map_or(USUAL, Duration::from_millis)
        .clamp(SOONEST, LATEST);
    Some(Batch {
        events,
        lost: result["truncated"].as_bool() == Some(true) && cursor.is_some(),
        more: result["hasMore"].as_bool() == Some(true) && cursor.is_some(),
        cursor,
        wait,
    })
}

fn occurrence_of(e: &Value) -> Option<Occurrence> {
    let id = e["eventId"].as_str().filter(|i| !i.is_empty())?;
    let data = &e["data"];
    Some(Occurrence {
        // Its place in a unique key is limited.
        id: if id.len() <= 100 {
            id.to_owned()
        } else {
            digest(id)
        },
        at: e["timestamp"]
            .as_str()
            .unwrap_or_default()
            .chars()
            .take(40)
            .collect(),
        data: (serde_json::to_vec(data).map_or(0, |v| v.len()) <= MAX_DATA).then(|| data.clone()),
    })
}

fn digest(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use serde_json::json;

    use super::*;

    #[test]
    fn events_say_what_they_want_and_what_stops_them() {
        let event = |delivery: Value, schema: Value| {
            event_of(
                &json!({ "name": "incident.created", "description": "A new incident.",
                              "delivery": delivery, "inputSchema": schema }),
            )
        };
        let schema = json!({ "type": "object", "required": ["service"], "properties": {
            "service": { "type": "string" },
            "severity": { "type": "string", "enum": ["P1", "P2"] },
            "deep": { "type": "object" } } });
        let e = event(json!(["webhook", "poll"]), schema.clone()).unwrap();
        // What no form can ask for is left out when it is not required.
        assert_eq!((e.fields.len(), e.obstacle), (2, None));
        assert!(e.accepts(&json!({ "service": "web", "severity": "P1" })));
        assert!(!e.accepts(&json!({ "severity": "P1" })));
        assert_eq!(
            event(json!(["webhook", "push"]), schema).unwrap().obstacle,
            Some(Obstacle::OnlySent)
        );
        let deep =
            json!({ "type": "object", "required": ["deep"], "properties": { "deep": { "type": "object" } } });
        assert_eq!(
            event(json!(["poll"]), deep).unwrap().obstacle,
            Some(Obstacle::Arguments)
        );
        let marked = json!({ "type": "object", "properties": {
            "a": { "type": "string", "x-mcp-header": "not a name" } } });
        assert!(event(json!(["poll"]), marked).is_none());
        assert!(event_of(&json!({ "name": "a\nb", "delivery": ["poll"] })).is_none());
    }

    #[test]
    fn a_batch_is_bounded_whatever_the_server_says() {
        let of = |v: Value| batch_of(&v);
        let b = of(json!({ "events": [
            { "eventId": "1", "timestamp": "2026-12-25T10:00:00Z", "data": { "n": 1 } },
            { "timestamp": "2026-12-25T10:00:00Z", "data": {} },
            { "eventId": "x".repeat(500), "data": { "text": "y".repeat(MAX_DATA) } },
        ], "cursor": "c1", "hasMore": true, "truncated": true, "nextPollMs": 1 }))
        .unwrap();
        assert_eq!(b.events.len(), 2, "one without an identifier is left out");
        assert_eq!(b.events[0].data, Some(json!({ "n": 1 })));
        assert_eq!((b.events[1].id.len(), &b.events[1].data), (64, &None));
        assert_eq!((b.more, b.lost, b.wait), (true, true, SOONEST));

        // Without a place to go on from, asking again at once would never end.
        let b = of(json!({ "events": [], "hasMore": true, "truncated": true })).unwrap();
        assert_eq!((b.more, b.lost, b.wait), (false, false, USUAL));
        let b = of(json!({ "events": [], "nextPollMs": u64::MAX })).unwrap();
        assert_eq!(b.wait, LATEST);
        assert!(of(json!({ "events": [], "cursor": "c".repeat(MAX_CURSOR + 1) })).is_none());
        assert!(of(json!({})).is_none());
    }
}

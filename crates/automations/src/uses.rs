//! What the program of an automation does in Bragnan by itself (ADR-0290).
//!
//! A version declares each thing it uses: the tool, what on (this table, this API), and for what leaves Bragnan how many times a
//! day. The person approves them with the version. A program calls the assistant's own tools, by the same names and with the same
//! arguments, but only those listed here: one that an approved version uses goes on existing for as long as people keep it.

use bragnan_core::error::FieldError;
use serde::{Deserialize, Serialize};

/// What one version may use, at most.
pub const MOST_USES: usize = 12;
/// How many times a day it may do something that leaves Bragnan, at most.
pub const MOST_A_DAY: i64 = 100;

/// What a use does to what the person has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = AutomationUseDoes)]
pub enum Does {
    Reads,
    Changes,
    /// Something leaves Bragnan: it is counted, so many times a day.
    Sends,
}

/// What a use is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum On {
    /// Nothing in particular: the tasks of the person, their files.
    All,
    Table,
    Api,
    /// One operation of an API: `POST /2/tweets`.
    Operation,
}

/// A tool a program may use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Known {
    pub tool: &'static str,
    pub does: Does,
    pub on: On,
}

const fn known(tool: &'static str, does: Does, on: On) -> Known {
    Known { tool, does, on }
}

/// Never what deletes for good, pays, opens the vault, changes settings, permissions or automations.
pub const KNOWN: [Known; 12] = [
    known("find_rows", Does::Reads, On::Table),
    known("save_rows", Does::Changes, On::Table),
    known("list_tasks", Does::Reads, On::All),
    known("create_task", Does::Changes, On::All),
    known("update_task", Does::Changes, On::All),
    known("find_files", Does::Reads, On::All),
    known("read_file", Does::Reads, On::All),
    known("write_file", Does::Changes, On::All),
    known("calendar_list_events", Does::Reads, On::All),
    known("calendar_create_event", Does::Sends, On::All),
    known("api_read", Does::Reads, On::Api),
    known("api_write", Does::Sends, On::Operation),
];

pub fn find(tool: &str) -> Option<&'static Known> {
    KNOWN.iter().find(|k| k.tool == tool)
}

/// One thing a version uses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = AutomationUse)]
pub struct Use {
    /// One of the tools a program may use.
    pub tool: String,
    /// The table or the API: its name as the assistant gives it, its id once the version is written, so that a new name changes
    /// nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<String>,
    /// Its name when the version was written, for the person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Of an API: a method and a path, whose `{parts}` may be anything.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<String>,
    /// What leaves Bragnan: how many times a day (in the time zone of the automation).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub per_day: Option<i64>,
}

fn wrong(code: &str) -> FieldError {
    FieldError {
        field: "uses".into(),
        code: code.into(),
    }
}

/// `post /2/tweets/` gives `POST /2/tweets`. Deleting is never for a program.
pub fn operation(said: &str) -> Option<String> {
    let (method, path) = said.trim().split_once(' ')?;
    let (method, path) = (method.to_ascii_uppercase(), path.trim());
    let path = path
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .trim_end_matches('/');
    let ok = matches!(method.as_str(), "POST" | "PUT" | "PATCH")
        && path.starts_with('/')
        && path.len() > 1
        && path.len() <= 300
        && !path.contains("..")
        && !path.chars().any(|c| c.is_control() || c.is_whitespace());
    ok.then(|| format!("{method} {path}"))
}

/// Whether a call is the operation that was approved: the same method, and the same path part by part.
pub fn is_operation(approved: &str, method: &str, path: &str) -> bool {
    let Some((m, p)) = approved.split_once(' ') else {
        return false;
    };
    let path = path
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .trim_matches('/');
    // Written otherwise, it could be another place for who receives it.
    if path.contains('%') || path.contains('\\') || path.split('/').any(|s| matches!(s, "." | ".." | "")) {
        return false;
    }
    let (asked, given): (Vec<&str>, Vec<&str>) = (
        path.split('/').collect(),
        p.trim_matches('/').split('/').collect(),
    );
    m == method
        && asked.len() == given.len()
        && asked
            .iter()
            .zip(&given)
            .all(|(a, g)| a == g || (g.starts_with('{') && g.ends_with('}')))
}

/// The uses in order, each written in one way; what is wrong goes to `errors`.
pub fn check(uses: &[Use], errors: &mut Vec<FieldError>) -> Vec<Use> {
    if uses.len() > MOST_USES {
        errors.push(wrong("too_many"));
    }
    let mut out: Vec<Use> = Vec::new();
    for u in uses.iter().take(MOST_USES) {
        let Some(k) = find(&u.tool) else {
            errors.push(wrong("tool"));
            continue;
        };
        let said = |s: &Option<String>| {
            s.as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        };
        let on = match k.on {
            On::All => None,
            _ => match said(&u.on).filter(|s| s.chars().count() <= 200) {
                Some(on) => Some(on),
                None => {
                    errors.push(wrong("on"));
                    continue;
                }
            },
        };
        let operation = match (k.on, u.operation.as_deref()) {
            (On::Operation, said) => match said.and_then(operation) {
                Some(o) => Some(o),
                None => {
                    errors.push(wrong("operation"));
                    continue;
                }
            },
            _ => None,
        };
        let per_day = match k.does {
            Does::Sends => match u.per_day {
                Some(n) if (1..=MOST_A_DAY).contains(&n) => Some(n),
                _ => {
                    errors.push(wrong("per_day"));
                    continue;
                }
            },
            _ => None,
        };
        let one = Use {
            tool: u.tool.clone(),
            name: on.as_ref().and_then(|_| said(&u.name)),
            on,
            operation,
            per_day,
        };
        // Twice the same would be twice as much a day.
        if out.iter().any(|o| same(o, &one)) {
            errors.push(wrong("twice"));
        } else {
            out.push(one);
        }
    }
    out
}

/// The same thing on the same thing, however many times a day.
fn same(a: &Use, b: &Use) -> bool {
    a.tool == b.tool && a.on == b.on && a.operation == b.operation
}

/// A version goes no further than another in what it uses: everything it has was given, and no more often.
pub fn within(asked: &[Use], given: &[Use]) -> bool {
    asked
        .iter()
        .all(|a| given.iter().any(|g| same(a, g) && a.per_day <= g.per_day))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(tool: &str, on: Option<&str>, operation: Option<&str>, per_day: Option<i64>) -> Use {
        Use {
            tool: tool.into(),
            on: on.map(str::to_owned),
            name: None,
            operation: operation.map(str::to_owned),
            per_day,
        }
    }

    #[test]
    fn what_may_be_declared() {
        let codes = |u: Use| {
            let mut e = Vec::new();
            let kept = check(&[u], &mut e);
            (kept.len(), e.into_iter().map(|e| e.code).collect::<Vec<_>>())
        };
        assert_eq!(codes(one("find_rows", Some("Books"), None, None)), (1, vec![]));
        assert_eq!(codes(one("list_tasks", None, None, None)), (1, vec![]));
        for (u, code) in [
            (one("delete_rows", Some("Books"), None, None), "tool"),
            (one("create_automation", None, None, None), "tool"),
            (one("find_rows", None, None, None), "on"),
            (one("api_write", Some("x"), None, Some(3)), "operation"),
            (
                one("api_write", Some("x"), Some("DELETE /posts"), Some(3)),
                "operation",
            ),
            (one("api_write", Some("x"), Some("POST /posts"), None), "per_day"),
            (
                one("api_write", Some("x"), Some("POST /posts"), Some(101)),
                "per_day",
            ),
        ] {
            assert_eq!(codes(u), (0, vec![code.to_owned()]));
        }
        let mut e = Vec::new();
        let twice = [
            one("find_rows", Some("a"), None, None),
            one("find_rows", Some("a"), None, None),
        ];
        assert_eq!((check(&twice, &mut e).len(), e.len()), (1, 1));
    }

    #[test]
    fn an_operation_is_the_one_that_was_approved() {
        assert_eq!(operation(" post /2/posts/?x=1").as_deref(), Some("POST /2/posts"));
        let ok = |approved: &str, method: &str, path: &str| is_operation(approved, method, path);
        assert!(ok("POST /2/posts", "POST", "/2/posts?draft=1"));
        assert!(ok("PATCH /pages/{id}", "PATCH", "/pages/42"));
        for (approved, method, path) in [
            ("POST /2/posts", "PUT", "/2/posts"),
            ("POST /2/posts", "POST", "/2/users"),
            ("POST /2/posts", "POST", "/2/posts/1"),
            ("PATCH /pages/{id}", "PATCH", "/pages/.."),
            ("PATCH /pages/{id}", "PATCH", "/pages/%2e%2e"),
            ("PATCH /pages/{id}", "PATCH", "/pages/"),
        ] {
            assert!(!ok(approved, method, path), "{approved} is not {method} {path}");
        }
    }

    #[test]
    fn a_version_goes_no_further() {
        let given = [
            one("find_rows", Some("a"), None, None),
            one("api_write", Some("x"), Some("POST /posts"), Some(5)),
        ];
        assert!(within(&[], &given));
        assert!(within(&given, &given));
        assert!(within(
            &[one("api_write", Some("x"), Some("POST /posts"), Some(2))],
            &given
        ));
        assert!(!within(
            &[one("api_write", Some("x"), Some("POST /posts"), Some(6))],
            &given
        ));
        assert!(!within(&[one("find_rows", Some("b"), None, None)], &given));
        assert!(!within(&[one("save_rows", Some("a"), None, None)], &given));
    }
}

//! GraphQL: whether a document only reads, and what an API's schema offers.

use serde_json::Value;

use crate::{MAX_OPERATIONS, Operation, OperationKind, short};

/// Longest description of one field or type.
const MAX_DETAIL: usize = 6_000;

/// Asks an API for its schema.
pub const INTROSPECTION: &str = "query Schema { __schema { \
     queryType { name } mutationType { name } \
     types { kind name description \
       fields { name description args { name description type { ...T } } type { ...T } } \
       inputFields { name description type { ...T } } \
       enumValues { name } possibleTypes { name } } } } \
   fragment T on __Type { kind name ofType { kind name ofType { kind name ofType { kind name \
     ofType { kind name } } } } }";

/// What a document does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Does {
    Read,
    /// It holds a mutation.
    Change,
}

/// Reads the definitions of a GraphQL document, without trusting anything that is not plainly a
/// query: an unknown word, a subscription or an unfinished document is an error.
pub fn does(document: &str) -> Result<Does, &'static str> {
    let tokens = tokens(document)?;
    let mut does = Does::Read;
    let mut found = false;
    let mut rest = tokens.as_slice();
    while let Some(first) = rest.first() {
        match first {
            Token::Open('{') => found = true,
            Token::Word("query") => found = true,
            Token::Word("mutation") => {
                found = true;
                does = Does::Change;
            }
            Token::Word("fragment") => {}
            _ => return Err("only queries and mutations can be sent"),
        }
        rest = definition(rest)?;
    }
    if found {
        Ok(does)
    } else {
        Err("the document holds no query")
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Token<'a> {
    Word(&'a str),
    Open(char),
    Close(char),
    Other,
}

/// The tokens that matter: words and brackets. Strings and comments are skipped, so nothing
/// written in them is taken for a definition.
fn tokens(text: &str) -> Result<Vec<Token<'_>>, &'static str> {
    const UNFINISHED: &str = "the document is not finished";
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'#' => {
                while i < bytes.len() && !matches!(bytes[i], b'\n' | b'\r') {
                    i += 1;
                }
            }
            b'"' if bytes[i..].starts_with(b"\"\"\"") => {
                i += 3;
                loop {
                    let here = bytes.get(i..).ok_or(UNFINISHED)?;
                    if here.is_empty() {
                        return Err(UNFINISHED);
                    }
                    if here.starts_with(b"\\\"\"\"") {
                        i += 4;
                    } else if here.starts_with(b"\"\"\"") {
                        i += 3;
                        break;
                    } else {
                        i += 1;
                    }
                }
                out.push(Token::Other);
            }
            b'"' => {
                i += 1;
                loop {
                    match bytes.get(i) {
                        Some(b'\\') => i += 2,
                        Some(b'"') => {
                            i += 1;
                            break;
                        }
                        Some(b'\n' | b'\r') | None => return Err(UNFINISHED),
                        Some(_) => i += 1,
                    }
                }
                out.push(Token::Other);
            }
            c @ (b'{' | b'(' | b'[') => {
                out.push(Token::Open(char::from(c)));
                i += 1;
            }
            c @ (b'}' | b')' | b']') => {
                out.push(Token::Close(char::from(c)));
                i += 1;
            }
            c if c.is_ascii_alphabetic() || c == b'_' => {
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                out.push(Token::Word(&text[start..i]));
            }
            c if c.is_ascii_whitespace() || c == b',' => i += 1,
            _ => {
                out.push(Token::Other);
                i += 1;
            }
        }
    }
    Ok(out)
}

/// Skips one definition: up to the end of its first `{…}` outside any parenthesis.
fn definition<'a, 'b>(tokens: &'b [Token<'a>]) -> Result<&'b [Token<'a>], &'static str> {
    let mut open: Vec<char> = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        match token {
            Token::Open(c) => open.push(*c),
            Token::Close(c) => {
                let expected = match open.pop() {
                    Some('{') => '}',
                    Some('(') => ')',
                    Some('[') => ']',
                    _ => return Err("the document's brackets do not match"),
                };
                if *c != expected {
                    return Err("the document's brackets do not match");
                }
                if open.is_empty() && *c == '}' {
                    return Ok(&tokens[i + 1..]);
                }
            }
            _ => {}
        }
    }
    Err("the document is not finished")
}

/// What a schema offers: its queries, its mutations, and the types they take and return.
pub fn operations(schema: &Value) -> Result<(Vec<Operation>, bool), &'static str> {
    let schema = schema
        .pointer("/data/__schema")
        .or_else(|| schema.get("__schema"))
        .ok_or("no_schema")?;
    let types = schema["types"].as_array().ok_or("no_schema")?;
    let root = |key: &str| schema[key]["name"].as_str();
    let (query, mutation) = (root("queryType"), root("mutationType"));
    let mut out = Vec::new();
    for (name, kind) in [(query, OperationKind::Query), (mutation, OperationKind::Mutation)] {
        let fields = name
            .and_then(|n| types.iter().find(|t| t["name"] == n))
            .and_then(|t| t["fields"].as_array());
        out.extend(fields.into_iter().flatten().filter_map(|f| field(f, kind)));
    }
    if out.is_empty() {
        return Err("no_operations");
    }
    for t in types {
        let name = t["name"].as_str().unwrap_or_default();
        let builtin = ["String", "Int", "Float", "Boolean", "ID"].contains(&name) || name.starts_with("__");
        if builtin || Some(name) == query || Some(name) == mutation || name.is_empty() {
            continue;
        }
        out.push(type_of(name, t));
    }
    let cut = out.len() > MAX_OPERATIONS;
    out.truncate(MAX_OPERATIONS);
    Ok((out, cut))
}

/// `[Issue!]!`
fn written(t: &Value) -> String {
    match t["kind"].as_str() {
        Some("NON_NULL") => format!("{}!", written(&t["ofType"])),
        Some("LIST") => format!("[{}]", written(&t["ofType"])),
        _ => t["name"].as_str().unwrap_or("…").to_owned(),
    }
}

fn signature(f: &Value) -> Option<String> {
    let name = f["name"].as_str()?;
    let args: Vec<String> = f["args"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| Some(format!("{}: {}", a["name"].as_str()?, written(&a["type"]))))
        .collect();
    let args = if args.is_empty() {
        String::new()
    } else {
        format!("({})", args.join(", "))
    };
    Some(format!("{name}{args}: {}", written(&f["type"])))
}

fn bounded(lines: &[String]) -> String {
    let text = lines.join("\n");
    if text.chars().count() <= MAX_DETAIL {
        return text;
    }
    text.chars().take(MAX_DETAIL).collect::<String>() + "…"
}

fn field(f: &Value, kind: OperationKind) -> Option<Operation> {
    let name = f["name"].as_str()?;
    let about = f["description"].as_str().unwrap_or_default();
    let mut lines = vec![format!("{} {}", kind.as_str(), signature(f)?)];
    if about.chars().count() > 200 {
        lines.push(short(about, 600));
    }
    for a in f["args"].as_array().into_iter().flatten() {
        let about = short(a["description"].as_str().unwrap_or_default(), 160);
        if let (Some(name), false) = (a["name"].as_str(), about.is_empty()) {
            lines.push(format!("- {name}: {about}"));
        }
    }
    Some(Operation {
        kind,
        name: short(name, 200),
        method: None,
        path: None,
        summary: short(about, 200),
        detail: bounded(&lines),
    })
}

fn type_of(name: &str, t: &Value) -> Operation {
    let kind = t["kind"]
        .as_str()
        .unwrap_or("TYPE")
        .to_ascii_lowercase()
        .replace('_', " ");
    let mut lines = vec![format!("{kind} {name}")];
    for f in t["fields"].as_array().into_iter().flatten() {
        lines.extend(signature(f).map(|s| format!("- {s}")));
    }
    for f in t["inputFields"].as_array().into_iter().flatten() {
        if let Some(name) = f["name"].as_str() {
            lines.push(format!("- {name}: {}", written(&f["type"])));
        }
    }
    let names = |key: &str| -> Vec<&str> {
        t[key]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v["name"].as_str())
            .collect()
    };
    let (values, possible) = (names("enumValues"), names("possibleTypes"));
    if !values.is_empty() {
        lines.push(values.join(" | "));
    }
    if !possible.is_empty() {
        lines.push(format!("one of: {}", possible.join(", ")));
    }
    Operation {
        kind: OperationKind::Type,
        name: short(name, 200),
        method: None,
        path: None,
        summary: short(t["description"].as_str().unwrap_or_default(), 200),
        detail: bounded(&lines),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_a_plain_query_reads() {
        for read in [
            "{ viewer { id } }",
            "query { viewer { id } }",
            "query Q($a: In = {x: [1, 2]}) @live { f(a: $a, note: \"mutation { x }\") { id } }",
            "# mutation { x }\nquery A { a } fragment F on T { b } query B { c }",
            "query { a(text: \"\"\"he said \\\"\"\" mutation { x } \"\"\") }",
        ] {
            assert_eq!(does(read), Ok(Does::Read), "{read}");
        }
        for change in [
            "mutation { x }",
            "query A { a } mutation B { b }",
            "fragment F on T { b } mutation M($a: ID!) { b(id: $a) { ...F } }",
            "query { a(text: \"\\\"\") } mutation { x }",
            ", mutation { x }",
        ] {
            assert_eq!(does(change), Ok(Does::Change), "{change}");
        }
        for refused in [
            "",
            "fragment F on T { a }",
            "subscription { a }",
            "query { a",
            "query { a } }",
            "query { a(b: \"x) }",
            "Mutation { a }",
            "query { a ) }",
            "type A { b: C }",
            "query",
        ] {
            assert!(does(refused).is_err(), "{refused}");
        }
    }

    #[test]
    fn a_schema_lists_its_queries_mutations_and_types() {
        let id = json!({ "kind": "NON_NULL", "ofType": { "kind": "SCALAR", "name": "ID" } });
        let schema = json!({ "data": { "__schema": {
            "queryType": { "name": "Query" }, "mutationType": { "name": "Mutation" },
            "types": [
                { "kind": "OBJECT", "name": "Query", "fields": [{ "name": "issue", "description": "One issue",
                    "args": [{ "name": "id", "type": id, "description": "Its id" }],
                    "type": { "kind": "OBJECT", "name": "Issue" } }] },
                { "kind": "OBJECT", "name": "Mutation", "fields": [{ "name": "closeIssue", "args": [],
                    "type": { "kind": "LIST", "ofType": { "kind": "OBJECT", "name": "Issue" } } }] },
                { "kind": "OBJECT", "name": "Issue", "fields": [{ "name": "id", "args": [], "type": id }] },
                { "kind": "ENUM", "name": "State", "enumValues": [{ "name": "OPEN" }, { "name": "DONE" }] },
                { "kind": "SCALAR", "name": "String" }
            ] } } });
        let (ops, cut) = operations(&schema).unwrap();
        assert!(!cut);
        let names: Vec<&str> = ops.iter().map(|o| o.name.as_str()).collect();
        assert_eq!(names, ["issue", "closeIssue", "Issue", "State"]);
        assert_eq!(ops[0].detail, "query issue(id: ID!): Issue\n- id: Its id");
        assert_eq!(ops[1].detail, "mutation closeIssue: [Issue]");
        assert_eq!(ops[3].detail, "enum State\nOPEN | DONE");
        assert_eq!(operations(&json!({ "errors": [] })), Err("no_schema"));
    }
}

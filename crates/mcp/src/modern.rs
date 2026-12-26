//! What the revision 2026-07-28 of the protocol changed (ADR-0164): no handshake and no session. Each
//! request says the version it speaks, who sends it and what it can do; over HTTP the same is in headers.
//! A server that needs something from the person ends the call with questions, and the call is made again
//! with the answers.

use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::{events, screens};

/// The revisions without a handshake, newest first.
pub const MODERN: &[&str] = &["2026-07-28"];

const VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const CLIENT: &str = "io.modelcontextprotocol/clientInfo";
const CAPABILITIES: &str = "io.modelcontextprotocol/clientCapabilities";
pub const SERVER: &str = "io.modelcontextprotocol/serverInfo";

/// Errors only a server of these revisions gives.
pub const HEADER_MISMATCH: i64 = -32020;
pub const MISSING_CAPABILITY: i64 = -32021;
pub const UNSUPPORTED_VERSION: i64 = -32022;

/// Questions one call may ask at once, and fields one of them may have.
const MAX_QUESTIONS: usize = 5;
const MAX_FIELDS: usize = 20;
const MAX_CHOICES: usize = 200;
/// Longest message or label kept.
const MAX_WORDS: usize = 1000;
/// Longest state a server may have echoed back.
const MAX_STATE: usize = 64 * 1024;

pub fn is_modern(version: &str) -> bool {
    MODERN.contains(&version)
}

/// `params`, with what each request must say about the client.
pub fn with_meta(mut params: Value, version: &str) -> Value {
    if !params.is_object() {
        params = json!({});
    }
    params["_meta"] = json!({
        VERSION: version,
        CLIENT: { "name": "Bragnan", "version": env!("CARGO_PKG_VERSION") },
        CAPABILITIES: {
            "elicitation": { "form": {}, "url": {} },
            "extensions": { screens::EXTENSION: screens::capability(), events::EXTENSION: {} }
        }
    });
    params
}

/// The version a request declares, when it is of these revisions.
pub fn declared(params: &Value) -> Option<&str> {
    params["_meta"][VERSION].as_str()
}

/// Whether the client can be asked by a form.
pub fn has_capabilities(params: &Value) -> bool {
    params["_meta"][CAPABILITIES].is_object()
}

/// A text as the value of a header: itself, or in Base64 when a header cannot have it as it is.
pub fn header_value(text: &str) -> String {
    let plain = text.bytes().all(|b| (0x20..=0x7e).contains(&b) || b == b'\t')
        && text.trim() == text
        && !(text.starts_with("=?base64?") && text.ends_with("?="));
    if plain {
        text.to_owned()
    } else {
        format!("=?base64?{}?=", STANDARD.encode(text))
    }
}

/// What a header says, decoded. `None`: it is not one of the two forms.
pub fn header_text(value: &str) -> Option<String> {
    match value.strip_prefix("=?base64?").and_then(|v| v.strip_suffix("?=")) {
        Some(encoded) => String::from_utf8(STANDARD.decode(encoded).ok()?).ok(),
        None => Some(value.to_owned()),
    }
}

/// The parameters of a tool its server wants in headers: the name of the header, and the path of the value.
/// `None` when a mark is wrong: the tool is left out, as the protocol asks.
pub fn marked(schema: &Value) -> Option<Vec<(String, Vec<String>)>> {
    let mut found = Vec::new();
    walk(schema, &mut Vec::new(), true, &mut found)?;
    let mut names: Vec<String> = found.iter().map(|(n, _)| n.to_ascii_lowercase()).collect();
    names.sort();
    let all = names.len();
    names.dedup();
    (names.len() == all).then_some(found)
}

const MARK: &str = "x-mcp-header";

/// `reached`: only `properties` were crossed to get here.
fn walk(
    schema: &Value,
    path: &mut Vec<String>,
    reached: bool,
    found: &mut Vec<(String, Vec<String>)>,
) -> Option<()> {
    let object = match schema {
        Value::Object(o) => o,
        Value::Array(all) => {
            return all.iter().try_for_each(|s| walk(s, path, false, found));
        }
        _ => return Some(()),
    };
    if let Some(name) = object.get(MARK) {
        let name = name.as_str().filter(|n| token(n))?;
        let kind = object.get("type").and_then(Value::as_str)?;
        if !reached || path.is_empty() || !matches!(kind, "string" | "integer" | "boolean") {
            return None;
        }
        found.push((name.to_owned(), path.clone()));
    }
    for (key, value) in object {
        match (key.as_str(), value) {
            ("properties", Value::Object(properties)) => {
                for (name, inner) in properties {
                    path.push(name.clone());
                    walk(inner, path, reached, found)?;
                    path.pop();
                }
            }
            // Values, not schemas: a word there is not a mark.
            ("default" | "const" | "enum" | "examples", _) | (MARK, _) => {}
            _ => walk(value, path, false, found)?,
        }
    }
    Some(())
}

/// A name as HTTP headers have them.
fn token(name: &str) -> bool {
    (1..=100).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}

/// The headers of a call: those its server marked, with their values in `arguments`.
pub fn param_headers(schema: &Value, arguments: &Value) -> Vec<(String, String)> {
    marked(schema)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(name, path)| {
            let value = path.iter().try_fold(arguments, |v, key| v.get(key))?;
            let text = match value {
                Value::String(s) => s.clone(),
                Value::Bool(b) => b.to_string(),
                Value::Number(n) if n.is_i64() || n.is_u64() => n.to_string(),
                _ => return None,
            };
            Some((format!("Mcp-Param-{name}"), header_value(&text)))
        })
        .collect()
}

// ── Questions of a server ───────────────────────────────────────────────────

/// What a server asks the person before it goes on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = ServerQuestion)]
pub struct Question {
    /// The name the server gave it: its answer goes back under it.
    pub key: String,
    /// In the words of the server.
    pub message: String,
    /// A page to open, for what must not go through here (a sign-in, a payment). No field then.
    pub url: Option<String>,
    pub fields: Vec<Field>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = ServerQuestionField)]
pub struct Field {
    pub name: String,
    pub title: String,
    pub description: Option<String>,
    pub kind: FieldKind,
    pub required: bool,
    /// What can be picked, for `choice` and `choices`.
    pub choices: Vec<FieldChoice>,
    #[schema(value_type = Option<Object>)]
    pub default: Option<Value>,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = ServerQuestionFieldKind)]
pub enum FieldKind {
    Text,
    Email,
    Url,
    Date,
    DateTime,
    Number,
    Integer,
    Switch,
    Choice,
    Choices,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = ServerQuestionChoice)]
pub struct FieldChoice {
    pub value: String,
    pub title: String,
}

/// What a call gave: its result, or questions to answer before it is made again.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    Done(Value),
    Asks(Asked),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Asked {
    pub questions: Vec<Question>,
    /// The server's own, given back as it is.
    pub state: Option<String>,
}

/// Questions, and the server that asks them: what the person is shown.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = ServerAsks)]
pub struct Asks {
    pub server: String,
    pub questions: Vec<Question>,
}

/// The answers a call is made again with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Answers {
    /// For each question, by its key.
    pub responses: Map<String, Value>,
    pub state: Option<String>,
}

pub(crate) fn words(v: &Value) -> Option<String> {
    let s: String = v.as_str()?.trim().chars().take(MAX_WORDS).collect();
    (!s.is_empty()).then_some(s)
}

/// The result of a call, read. `None`: it asks for something Bragnan never said it can do.
pub fn reply_of(result: Value) -> Option<Reply> {
    if result["resultType"].as_str() != Some("input_required") {
        return Some(Reply::Done(result));
    }
    let state = match &result["requestState"] {
        Value::Null => None,
        Value::String(s) if s.len() <= MAX_STATE => Some(s.clone()),
        _ => return None,
    };
    let mut questions = Vec::new();
    if let Some(requests) = result["inputRequests"].as_object() {
        if requests.len() > MAX_QUESTIONS {
            return None;
        }
        for (key, request) in requests {
            questions.push(question(key, request)?);
        }
    }
    if questions.is_empty() && state.is_none() {
        return None;
    }
    Some(Reply::Asks(Asked { questions, state }))
}

fn question(key: &str, request: &Value) -> Option<Question> {
    if request["method"].as_str() != Some("elicitation/create") || key.len() > 200 {
        return None;
    }
    let params = &request["params"];
    let message = words(&params["message"])?;
    match params["mode"].as_str().unwrap_or("form") {
        "url" => {
            // Shown to the person, who opens it: a web page, and nothing that signs in by itself.
            let url = params["url"].as_str().filter(|u| u.len() <= 2000)?;
            let parsed = bragnan_net::validate_url(url).ok()?;
            (parsed.scheme() == "https").then(|| Question {
                key: key.to_owned(),
                message,
                url: Some(url.to_owned()),
                fields: Vec::new(),
            })
        }
        "form" => {
            let schema = &params["requestedSchema"];
            let properties = schema["properties"].as_object()?;
            if properties.is_empty() || properties.len() > MAX_FIELDS {
                return None;
            }
            let required = |name: &str| {
                schema["required"]
                    .as_array()
                    .is_some_and(|r| r.iter().any(|x| x.as_str() == Some(name)))
            };
            let fields = properties
                .iter()
                .map(|(name, s)| field(name, s, required(name)))
                .collect::<Option<Vec<_>>>()?;
            Some(Question {
                key: key.to_owned(),
                message,
                url: None,
                fields,
            })
        }
        _ => None,
    }
}

fn choices(schema: &Value) -> Vec<FieldChoice> {
    let titled = schema["oneOf"].as_array().or(schema["anyOf"].as_array());
    let named = titled.into_iter().flatten().filter_map(|c| {
        let value = c["const"].as_str()?.to_owned();
        Some(FieldChoice {
            title: words(&c["title"]).unwrap_or_else(|| value.clone()),
            value,
        })
    });
    let bare = schema["enum"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|value| FieldChoice {
            value: value.to_owned(),
            title: value.to_owned(),
        });
    named.chain(bare).take(MAX_CHOICES + 1).collect()
}

/// The arguments a schema asks for, as fields of a form. One that no form can ask for is left out when it is
/// optional; `None` when it is required, or when there are too many.
pub fn fields_of(schema: &Value) -> Option<Vec<Field>> {
    let Some(properties) = schema["properties"].as_object() else {
        return Some(Vec::new());
    };
    let wanted = |name: &str| {
        schema["required"]
            .as_array()
            .is_some_and(|r| r.iter().any(|x| x.as_str() == Some(name)))
    };
    let mut out = Vec::new();
    for (name, s) in properties {
        match field(name, s, wanted(name)) {
            Some(f) => out.push(f),
            None if wanted(name) => return None,
            None => {}
        }
    }
    (out.len() <= MAX_FIELDS).then_some(out)
}

fn field(name: &str, s: &Value, required: bool) -> Option<Field> {
    if name.is_empty() || name.len() > 200 {
        return None;
    }
    let mut picks = Vec::new();
    let kind = match s["type"].as_str()? {
        "string" => {
            picks = choices(s);
            match (picks.is_empty(), s["format"].as_str()) {
                (false, _) => FieldKind::Choice,
                (_, Some("email")) => FieldKind::Email,
                (_, Some("uri")) => FieldKind::Url,
                (_, Some("date")) => FieldKind::Date,
                (_, Some("date-time")) => FieldKind::DateTime,
                _ => FieldKind::Text,
            }
        }
        "number" => FieldKind::Number,
        "integer" => FieldKind::Integer,
        "boolean" => FieldKind::Switch,
        "array" => {
            picks = choices(&s["items"]);
            if picks.is_empty() {
                return None;
            }
            FieldKind::Choices
        }
        _ => return None,
    };
    if picks.len() > MAX_CHOICES {
        return None;
    }
    let (min, max) = match kind {
        FieldKind::Number | FieldKind::Integer => ("minimum", "maximum"),
        FieldKind::Choices => ("minItems", "maxItems"),
        _ => ("minLength", "maxLength"),
    };
    Some(Field {
        name: name.to_owned(),
        title: words(&s["title"]).unwrap_or_else(|| name.to_owned()),
        description: words(&s["description"]),
        kind,
        required,
        choices: picks,
        default: s.get("default").filter(|d| !d.is_null()).cloned(),
        min: s[min].as_f64(),
        max: s[max].as_f64(),
    })
}

/// Why an answer was not taken: the name of the field, and a code.
pub type Refused = (String, &'static str);

/// The answers of the person to `questions`, as the server expects them. `given`: for each question, by its
/// key, the values of its fields.
pub fn accepted(questions: &[Question], given: &Value) -> Result<Map<String, Value>, Refused> {
    let mut out = Map::new();
    for q in questions {
        if q.url.is_some() {
            out.insert(q.key.clone(), json!({ "action": "accept" }));
            continue;
        }
        let mut content = Map::new();
        for f in &q.fields {
            match given[&q.key].get(&f.name).filter(|v| !v.is_null()) {
                Some(v) => {
                    content.insert(
                        f.name.clone(),
                        fitting(f, v).map_err(|code| (f.name.clone(), code))?,
                    );
                }
                None if f.required => return Err((f.name.clone(), "required")),
                None => {}
            }
        }
        out.insert(q.key.clone(), json!({ "action": "accept", "content": content }));
    }
    Ok(out)
}

fn fitting(f: &Field, v: &Value) -> Result<Value, &'static str> {
    let within = |n: f64| {
        if f.min.is_some_and(|m| n < m) || f.max.is_some_and(|m| n > m) {
            Err("out_of_range")
        } else {
            Ok(())
        }
    };
    let offered = |s: &str| f.choices.iter().any(|c| c.value == s);
    match f.kind {
        FieldKind::Switch => v.as_bool().map(Value::Bool).ok_or("invalid"),
        FieldKind::Number => {
            within(v.as_f64().ok_or("invalid")?)?;
            Ok(v.clone())
        }
        FieldKind::Integer => {
            within(v.as_i64().ok_or("invalid")? as f64)?;
            Ok(v.clone())
        }
        FieldKind::Choice => match v.as_str() {
            Some(s) if offered(s) => Ok(v.clone()),
            _ => Err("invalid"),
        },
        FieldKind::Choices => {
            let all = v.as_array().ok_or("invalid")?;
            if !all.iter().all(|x| x.as_str().is_some_and(offered)) {
                return Err("invalid");
            }
            within(all.len() as f64)?;
            Ok(v.clone())
        }
        FieldKind::Text | FieldKind::Email | FieldKind::Url | FieldKind::Date | FieldKind::DateTime => {
            let s = v.as_str().map(str::trim).ok_or("invalid")?;
            if s.is_empty() && f.required {
                return Err("required");
            }
            if s.len() > 20_000 {
                return Err("too_long");
            }
            if !s.is_empty() {
                within(s.chars().count() as f64)?;
            }
            let ok = match f.kind {
                _ if s.is_empty() => true,
                FieldKind::Email => s.contains('@') && !s.contains(char::is_whitespace),
                FieldKind::Url => bragnan_net::validate_url(s).is_ok(),
                _ => true,
            };
            if ok { Ok(json!(s)) } else { Err("invalid") }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn headers_carry_any_text() {
        for (text, header) in [
            ("us-west1", "us-west1"),
            ("Hello, 世界", "=?base64?SGVsbG8sIOS4lueVjA==?="),
            (" padded ", "=?base64?IHBhZGRlZCA=?="),
            ("line1\nline2", "=?base64?bGluZTEKbGluZTI=?="),
            ("=?base64?literal?=", "=?base64?PT9iYXNlNjQ/bGl0ZXJhbD89?="),
        ] {
            assert_eq!(header_value(text), header);
            assert_eq!(header_text(header).as_deref(), Some(text));
        }
        assert_eq!(header_text("=?base64?***?="), None);
    }

    #[test]
    fn marked_parameters_become_headers() {
        let schema = json!({ "type": "object", "properties": {
            "region": { "type": "string", "x-mcp-header": "Region" },
            "query": { "type": "string" },
            "where": { "type": "object", "properties": { "row": { "type": "integer", "x-mcp-header": "Row" } } }
        }});
        assert_eq!(
            param_headers(&schema, &json!({ "region": "é", "where": { "row": 42 } })),
            vec![
                ("Mcp-Param-Region".to_owned(), "=?base64?w6k=?=".to_owned()),
                ("Mcp-Param-Row".to_owned(), "42".to_owned())
            ]
        );
        assert!(param_headers(&schema, &json!({ "query": "x" })).is_empty());
        let one = |s: Value| json!({ "type": "object", "properties": { "a": s } });
        for wrong in [
            one(json!({ "type": "string", "x-mcp-header": "" })),
            one(json!({ "type": "string", "x-mcp-header": "a b" })),
            one(json!({ "type": "number", "x-mcp-header": "A" })),
            one(json!({ "type": "array", "items": { "type": "string", "x-mcp-header": "A" } })),
            one(json!({ "anyOf": [{ "type": "string", "x-mcp-header": "A" }] })),
            json!({ "type": "object", "properties": {
                "a": { "type": "string", "x-mcp-header": "A" }, "b": { "type": "string", "x-mcp-header": "a" } } }),
        ] {
            assert!(marked(&wrong).is_none(), "{wrong}");
        }
    }

    fn form(properties: Value, required: Value) -> Value {
        json!({ "resultType": "input_required", "requestState": "s", "inputRequests": { "who": {
            "method": "elicitation/create",
            "params": { "message": "Which one?", "requestedSchema": {
                "type": "object", "properties": properties, "required": required } } } } })
    }

    #[test]
    fn questions_are_read_and_their_answers_checked() {
        let asked = form(
            json!({
                "name": { "type": "string", "title": "Name", "minLength": 2 },
                "age": { "type": "integer", "minimum": 18 },
                "color": { "type": "string", "oneOf": [{ "const": "#f00", "title": "Red" }] },
                "days": { "type": "array", "items": { "type": "string", "enum": ["mo", "tu"] }, "maxItems": 1 }
            }),
            json!(["name"]),
        );
        let Some(Reply::Asks(asked)) = reply_of(asked) else {
            panic!("questions expected");
        };
        assert_eq!(asked.state.as_deref(), Some("s"));
        let q = &asked.questions;
        let kinds: Vec<FieldKind> = q[0].fields.iter().map(|f| f.kind).collect();
        assert!(kinds.contains(&FieldKind::Choice) && kinds.contains(&FieldKind::Choices));
        let ok = accepted(
            q,
            &json!({ "who": { "name": "Ada", "age": 30, "color": "#f00", "days": ["mo"], "other": 1 } }),
        )
        .unwrap();
        assert_eq!(
            Value::Object(ok),
            json!({ "who": { "action": "accept",
                             "content": { "name": "Ada", "age": 30, "color": "#f00", "days": ["mo"] } } })
        );
        for (given, field, code) in [
            (json!({}), "name", "required"),
            (json!({ "name": "A" }), "name", "out_of_range"),
            (json!({ "name": "Ada", "age": 3 }), "age", "out_of_range"),
            (json!({ "name": "Ada", "color": "blue" }), "color", "invalid"),
            (
                json!({ "name": "Ada", "days": ["mo", "tu"] }),
                "days",
                "out_of_range",
            ),
        ] {
            assert_eq!(
                accepted(q, &json!({ "who": given })).unwrap_err(),
                (field.to_owned(), code)
            );
        }
    }

    #[test]
    fn what_was_never_offered_is_not_answered() {
        let one =
            |request: Value| json!({ "resultType": "input_required", "inputRequests": { "a": request } });
        assert!(reply_of(one(json!({ "method": "sampling/createMessage", "params": {} }))).is_none());
        let page = |url: &str| {
            one(json!({ "method": "elicitation/create",
                        "params": { "mode": "url", "message": "Sign in", "url": url } }))
        };
        assert!(reply_of(page("https://bank.example.org/pay")).is_some());
        assert!(reply_of(page("http://bank.example.org/pay")).is_none());
        assert!(reply_of(page("javascript:alert(1)")).is_none());
        assert!(reply_of(form(json!({ "deep": { "type": "object" } }), json!([]))).is_none());
        assert!(reply_of(json!({ "resultType": "input_required" })).is_none());
        assert_eq!(
            reply_of(json!({ "content": [] })),
            Some(Reply::Done(json!({ "content": [] })))
        );
    }
}

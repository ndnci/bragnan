//! Reads what an API can do from its OpenAPI document (3.x, or Swagger 2.0; JSON or YAML).
//!
//! Each operation is kept with what is needed to call it: its parameters and the shape of its body,
//! written in a few compact lines. The document is data written by others: its texts are cut, and
//! nothing in it changes where calls go.

use bragnan_net::Url;
use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};

use crate::{MAX_OPERATIONS, Operation, OperationKind, short};

const METHODS: [&str; 7] = ["get", "put", "post", "delete", "patch", "head", "options"];
/// Longest description of one operation.
const MAX_DETAIL: usize = 6_000;
/// How deep a body's shape is written.
const MAX_DEPTH: usize = 4;

/// What a document says.
#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    pub title: Option<String>,
    /// The API's address, when the document gives an absolute one.
    pub server: Option<String>,
    pub operations: Vec<Operation>,
    /// Some operations were left out ([`MAX_OPERATIONS`]).
    pub cut: bool,
}

/// A YAML document as JSON. Documents in the wild write bounds no 64-bit number holds
/// (DigitalOcean's does): they are rounded instead of making the whole document unreadable.
struct Yaml(Value);

impl<'de> Deserialize<'de> for Yaml {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        from.deserialize_any(YamlVisitor).map(Yaml)
    }
}

struct YamlVisitor;

impl<'de> Visitor<'de> for YamlVisitor {
    type Value = Value;

    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a value")
    }

    fn visit_bool<E>(self, v: bool) -> Result<Value, E> {
        Ok(v.into())
    }

    fn visit_i64<E>(self, v: i64) -> Result<Value, E> {
        Ok(v.into())
    }

    fn visit_u64<E>(self, v: u64) -> Result<Value, E> {
        Ok(v.into())
    }

    fn visit_i128<E>(self, v: i128) -> Result<Value, E> {
        Ok(i64::try_from(v).map_or_else(|_| (v as f64).into(), Value::from))
    }

    fn visit_u128<E>(self, v: u128) -> Result<Value, E> {
        Ok(u64::try_from(v).map_or_else(|_| (v as f64).into(), Value::from))
    }

    fn visit_f64<E>(self, v: f64) -> Result<Value, E> {
        Ok(v.into())
    }

    fn visit_str<E>(self, v: &str) -> Result<Value, E> {
        Ok(v.into())
    }

    fn visit_string<E>(self, v: String) -> Result<Value, E> {
        Ok(v.into())
    }

    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_none<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_some<D: Deserializer<'de>>(self, from: D) -> Result<Value, D::Error> {
        from.deserialize_any(self)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut from: A) -> Result<Value, A::Error> {
        let mut items = Vec::new();
        while let Some(Yaml(item)) = from.next_element()? {
            items.push(item);
        }
        Ok(items.into())
    }

    fn visit_map<A: MapAccess<'de>>(self, mut from: A) -> Result<Value, A::Error> {
        let mut map = Map::new();
        while let Some((name, Yaml(value))) = from.next_entry::<String, Yaml>()? {
            map.insert(name, value);
        }
        Ok(map.into())
    }
}

/// Parses a document. `base_url`: the connection's address, when it is known; operations are then
/// written relative to it. `from`: where the document was read, for its relative addresses.
pub fn parse(text: &str, base_url: Option<&str>, from: Option<&str>) -> Result<Document, &'static str> {
    let root: Value = if text.trim_start().starts_with('{') {
        serde_json::from_str(text).map_err(|_| "not_openapi")?
    } else {
        serde_saphyr::from_str::<Yaml>(text).map_err(|_| "not_openapi")?.0
    };
    let version = |key: &str, starts: &str| root[key].as_str().is_some_and(|v| v.starts_with(starts));
    if !version("openapi", "3.") && !version("swagger", "2.") {
        return Err("not_openapi");
    }
    let paths = root["paths"].as_object().ok_or("not_openapi")?;
    let server = server_of(&root, from);
    let prefix = match (&server, base_url) {
        (Some(server), Some(base)) => prefix_of(server, base),
        _ => String::new(),
    };
    let mut operations = Vec::new();
    let mut cut = false;
    'paths: for (path, item) in paths {
        if !path.starts_with('/') {
            continue;
        }
        let item = resolve(&root, item);
        let shared = item["parameters"].as_array().cloned().unwrap_or_default();
        for method in METHODS {
            let Some(op) = item.get(method).filter(|o| o.is_object()) else {
                continue;
            };
            if operations.len() == MAX_OPERATIONS {
                cut = true;
                break 'paths;
            }
            operations.push(operation(&root, &format!("{prefix}{path}"), method, op, &shared));
        }
    }
    if operations.is_empty() {
        return Err("no_operations");
    }
    Ok(Document {
        title: root["info"]["title"].as_str().map(|t| short(t, 80)),
        server,
        operations,
        cut,
    })
}

/// The first absolute address of the document (OpenAPI 3 `servers`, or Swagger's host and path).
fn server_of(root: &Value, from: Option<&str>) -> Option<String> {
    let from = from.and_then(|f| Url::parse(f).ok());
    let raw = if let Some(server) = root["servers"].get(0) {
        let mut url = server["url"].as_str()?.to_owned();
        if let Some(vars) = server["variables"].as_object() {
            for (name, var) in vars {
                if let Some(default) = var["default"].as_str() {
                    url = url.replace(&format!("{{{name}}}"), default);
                }
            }
        }
        url
    } else if let Some(host) = root["host"].as_str() {
        format!("https://{host}{}", root["basePath"].as_str().unwrap_or_default())
    } else {
        root["basePath"].as_str().unwrap_or("/").to_owned()
    };
    let url = match Url::parse(&raw) {
        Ok(url) => url,
        // Relative to the document.
        Err(_) => from?.join(&raw).ok()?,
    };
    if !matches!(url.scheme(), "http" | "https") || raw.contains('{') {
        return None;
    }
    let mut url = url;
    url.set_query(None);
    url.set_fragment(None);
    Some(url.as_str().trim_end_matches('/').to_owned())
}

/// What to put before the document's paths so they start at the connection's address: a document
/// served at `/api/v2` is read from a connection to `/api` with `/v2`.
fn prefix_of(server: &str, base: &str) -> String {
    let path = |u: &str| {
        Url::parse(u)
            .map(|u| u.path().trim_end_matches('/').to_owned())
            .unwrap_or_default()
    };
    let (server, base) = (path(server), path(base));
    match server.strip_prefix(&base) {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => rest.to_owned(),
        _ => String::new(),
    }
}

/// Follows a `$ref` inside the document (a few times at most: references may loop).
fn resolve<'a>(root: &'a Value, value: &'a Value) -> &'a Value {
    let mut value = value;
    for _ in 0..8 {
        let Some(pointer) = value
            .get("$ref")
            .and_then(Value::as_str)
            .and_then(|r| r.strip_prefix('#'))
        else {
            return value;
        };
        match root.pointer(pointer) {
            Some(found) => value = found,
            None => return value,
        }
    }
    value
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn operation(root: &Value, path: &str, method: &str, op: &Value, shared: &[Value]) -> Operation {
    let method = method.to_ascii_uppercase();
    let name = match text(op, "operationId") {
        "" => format!("{method} {path}"),
        id => id.to_owned(),
    };
    let summary = match (text(op, "summary"), text(op, "description")) {
        ("", description) => short(description, 200),
        (summary, _) => short(summary, 200),
    };
    let mut lines = vec![format!("{method} {path}")];
    let about = short(text(op, "description"), 600);
    if !about.is_empty() && about != summary {
        lines.push(about);
    }
    if op["deprecated"] == true {
        lines.push("Deprecated.".into());
    }
    let own = op["parameters"].as_array().cloned().unwrap_or_default();
    let mut body = None;
    let mut seen: Vec<(String, String)> = Vec::new();
    // An operation's own parameter replaces the path's of the same name.
    for p in own.iter().chain(shared) {
        let p = resolve(root, p);
        let (name, place) = (text(p, "name").to_owned(), text(p, "in").to_owned());
        if place == "body" {
            body = Some(("application/json", p["schema"].clone(), p["required"] == true));
            continue;
        }
        if name.is_empty() || place == "cookie" || seen.contains(&(name.clone(), place.clone())) {
            continue;
        }
        let schema = p.get("schema").unwrap_or(p);
        let mut line = format!("- {place} {name}: {}", shape(root, schema, 1));
        if p["required"] == true || place == "path" {
            line.push_str(", required");
        }
        let about = short(text(p, "description"), 160);
        if !about.is_empty() {
            line.push_str(&format!(" — {about}"));
        }
        lines.push(line);
        seen.push((name, place));
    }
    if let Some(request) = op.get("requestBody").map(|b| resolve(root, b))
        && let Some(content) = request["content"].as_object()
    {
        let kind = content
            .keys()
            .find(|k| k.contains("json"))
            .or_else(|| content.keys().next());
        if let Some(kind) = kind {
            body = Some((
                kind.as_str(),
                content[kind]["schema"].clone(),
                request["required"] == true,
            ));
        }
    }
    if let Some((kind, schema, required)) = body {
        let required = if required { ", required" } else { "" };
        lines.push(format!(
            "Body ({kind}{required}): {}",
            shape(root, &schema, MAX_DEPTH)
        ));
    }
    let detail = lines.join("\n");
    Operation {
        kind: OperationKind::Rest,
        name: short(&name, 200),
        method: Some(method),
        path: Some(path.to_owned()),
        summary,
        detail: if detail.chars().count() > MAX_DETAIL {
            detail.chars().take(MAX_DETAIL).collect::<String>() + "…"
        } else {
            detail
        },
    }
}

/// A schema as a compact shape: `{title: string, tags?: [string], state: "open"|"done"}`.
fn shape(root: &Value, schema: &Value, depth: usize) -> String {
    let schema = resolve(root, schema);
    if let Some(values) = schema["enum"].as_array() {
        let mut shown: Vec<String> = values.iter().take(20).map(Value::to_string).collect();
        if values.len() > 20 {
            shown.push("…".into());
        }
        return shown.join("|");
    }
    if let Some(all) = schema["allOf"].as_array() {
        let mut merged = Map::new();
        let mut required = Vec::new();
        for part in all {
            let part = resolve(root, part);
            if let Some(p) = part["properties"].as_object() {
                merged.extend(p.clone());
            }
            required.extend(part["required"].as_array().cloned().unwrap_or_default());
        }
        if merged.is_empty() {
            return all
                .first()
                .map(|s| shape(root, s, depth))
                .unwrap_or_else(|| "any".into());
        }
        let whole = serde_json::json!({ "properties": merged, "required": required });
        return shape(root, &whole, depth);
    }
    for key in ["oneOf", "anyOf"] {
        if let Some(any) = schema[key].as_array() {
            if depth == 0 {
                return "any".into();
            }
            let mut shown: Vec<String> = any.iter().take(4).map(|s| shape(root, s, depth - 1)).collect();
            shown.dedup();
            return shown.join(" | ");
        }
    }
    if let Some(properties) = schema["properties"].as_object() {
        if depth == 0 {
            return "object".into();
        }
        let required: Vec<&str> = schema["required"]
            .as_array()
            .map(|r| r.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        // What must be sent comes first, and is never what a long list leaves out.
        let (must, may): (Vec<_>, Vec<_>) = properties
            .iter()
            .partition(|(name, _)| required.contains(&name.as_str()));
        let mut fields: Vec<String> = Vec::new();
        for (name, value) in must.into_iter().chain(may) {
            let value = resolve(root, value);
            if value["readOnly"] == true {
                continue;
            }
            if fields.len() == 40 {
                fields.push("…".into());
                break;
            }
            let mark = if required.contains(&name.as_str()) {
                ""
            } else {
                "?"
            };
            fields.push(format!("{name}{mark}: {}", shape(root, value, depth - 1)));
        }
        return format!("{{{}}}", fields.join(", "));
    }
    let kind = match &schema["type"] {
        Value::String(s) => s.clone(),
        // OpenAPI 3.1: several types, often with "null".
        Value::Array(types) => types
            .iter()
            .filter_map(Value::as_str)
            .filter(|t| *t != "null")
            .collect::<Vec<_>>()
            .join("|"),
        _ => String::new(),
    };
    match kind.as_str() {
        "array" if depth > 0 => format!("[{}]", shape(root, &schema["items"], depth - 1)),
        "" if schema.get("items").is_some() && depth > 0 => {
            format!("[{}]", shape(root, &schema["items"], depth - 1))
        }
        "" => "any".into(),
        _ => match schema["format"].as_str() {
            Some(format) if format.len() <= 20 => format!("{kind} ({format})"),
            _ => kind,
        },
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const NOTES: &str = r##"
openapi: 3.1.0
info: { title: Notes, version: "1" }
servers: [{ url: "/api/v2" }]
paths:
  /notes/{id}:
    parameters:
      - { name: id, in: path, required: true, schema: { type: string, format: uuid } }
    get:
      operationId: getNote
      summary: Read a note
    patch:
      operationId: updateNote
      description: Changes a note.
      requestBody:
        required: true
        content:
          application/json:
            schema: { $ref: "#/components/schemas/Note" }
  /notes:
    get:
      summary: List the notes
      parameters:
        - $ref: "#/components/parameters/Limit"
components:
  parameters:
    Limit:
      name: limit
      in: query
      description: How many
      schema: { type: integer, maximum: 18446744073709552000 }
  schemas:
    Note:
      type: object
      required: [title]
      properties:
        id: { type: string, readOnly: true }
        title: { type: string }
        tags: { type: array, items: { type: string } }
        state: { enum: [open, done] }
        parent: { $ref: "#/components/schemas/Note" }
"##;

    #[test]
    fn a_document_says_how_to_call_each_operation() {
        let doc = parse(
            NOTES,
            Some("https://notes.example.org/api"),
            Some("https://notes.example.org/openapi.yaml"),
        )
        .unwrap();
        assert_eq!(doc.title.as_deref(), Some("Notes"));
        assert_eq!(doc.server.as_deref(), Some("https://notes.example.org/api/v2"));
        let names: Vec<&str> = doc.operations.iter().map(|o| o.name.as_str()).collect();
        assert_eq!(names, ["GET /v2/notes", "getNote", "updateNote"]);
        let update = &doc.operations[2];
        assert_eq!(update.path.as_deref(), Some("/v2/notes/{id}"));
        assert_eq!(update.method.as_deref(), Some("PATCH"));
        assert!(update.detail.contains("- path id: string (uuid), required"));
        // What must be sent comes first, a schema that contains itself stops, and fields the API
        // sets are left out.
        assert!(
            update
                .detail
                .contains(r#"{title: string, parent?: {title: string, parent?: {"#),
            "{}",
            update.detail
        );
        assert!(
            doc.operations[0]
                .detail
                .contains("- query limit: integer — How many")
        );
    }

    #[test]
    fn swagger_two_is_read_too() {
        let doc = parse(
            r##"{"swagger":"2.0","info":{"title":"Pets"},"host":"pets.example.org","basePath":"/v1",
                "paths":{"/pets":{"post":{"operationId":"addPet","parameters":[
                  {"in":"body","name":"pet","required":true,"schema":{"$ref":"#/definitions/Pet"}}]}}},
                "definitions":{"Pet":{"type":"object","properties":{"name":{"type":"string"}}}}}"##,
            None,
            None,
        )
        .unwrap();
        assert_eq!(doc.server.as_deref(), Some("https://pets.example.org/v1"));
        assert!(
            doc.operations[0]
                .detail
                .contains("Body (application/json, required): {name?: string}")
        );
    }

    #[test]
    fn anything_else_is_refused() {
        assert_eq!(parse("{}", None, None), Err("not_openapi"));
        assert_eq!(parse("<html></html>", None, None), Err("not_openapi"));
        assert_eq!(
            parse(r#"{"openapi":"3.0.0","paths":{}}"#, None, None),
            Err("no_operations")
        );
    }

    #[test]
    fn paths_start_at_the_address_of_the_connection() {
        assert_eq!(
            prefix_of("https://a.example/api/v2", "https://a.example/api"),
            "/v2"
        );
        assert_eq!(prefix_of("https://a.example/v1", "https://a.example/v1"), "");
        assert_eq!(prefix_of("https://a.example/v12", "https://a.example/v1"), "");
        assert_eq!(prefix_of("https://b.example", "https://a.example/v1"), "");
    }
}

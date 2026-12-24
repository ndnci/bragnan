//! Everything else: any operation of the instance, found and called from its own description of its API.

use std::io::Read as _;

use anyhow::{Context as _, Result, ensure};
use reqwest::Method;
use serde_json::{Map, Value, json};

use crate::show::{clean, columns, short};
use crate::things::{Out, json_text, rows, text};
use bragnan_paired::http::Client;

/// A word that is a way to call, whatever its case.
pub fn method(word: &str) -> Option<Method> {
    match word.to_uppercase().as_str() {
        "GET" => Some(Method::GET),
        "POST" => Some(Method::POST),
        "PUT" => Some(Method::PUT),
        "PATCH" => Some(Method::PATCH),
        "DELETE" => Some(Method::DELETE),
        _ => None,
    }
}

/// `/tasks` is `/api/v1/tasks`; the token never leaves for another address.
fn full(path: &str) -> Result<String> {
    ensure!(
        path.starts_with('/') && !path.starts_with("//"),
        "a path starts with /, such as /tasks"
    );
    Ok(if path.starts_with("/api/") {
        path.to_owned()
    } else {
        format!("/api/v1{path}")
    })
}

/// What is sent: JSON written here, `-` for the standard input, or `@file`.
fn body(said: &str) -> Result<Value> {
    let text = match said.strip_prefix('@') {
        Some(file) => std::fs::read_to_string(file).with_context(|| file.to_owned())?,
        None if said == "-" => {
            let mut text = String::new();
            std::io::stdin().read_to_string(&mut text)?;
            text
        }
        None => said.to_owned(),
    };
    serde_json::from_str(&text).context("what is sent must be JSON")
}

pub async fn call(client: &mut Client, method: Method, path: &str, said: Option<&str>) -> Result<()> {
    let mut request = client.request(method, &full(path)?).await?;
    if let Some(said) = said {
        request = request.json(&body(said)?);
    }
    let bytes = client.checked(request.send().await?).await?.bytes().await?;
    match serde_json::from_slice::<Value>(&bytes) {
        Ok(answer) => println!("{}", json_text(&answer)),
        Err(_) if bytes.is_empty() => {}
        // A picture or an export, for a file or a pipe.
        Err(_) => std::io::Write::write_all(&mut std::io::stdout().lock(), &bytes)?,
    }
    Ok(())
}

/// The operation of that name, or those whose name, path or words have all of `words`.
fn matching<'a>(api: &'a Value, words: &[String]) -> Vec<(String, &'a str, &'a Value)> {
    let Some(paths) = api["paths"].as_object() else {
        return Vec::new();
    };
    let words: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    let all = || {
        paths.iter().flat_map(|(path, ways)| {
            ways.as_object()
                .into_iter()
                .flatten()
                .map(move |(m, op)| (path, m, op))
        })
    };
    let named = |op: &Value| words.len() == 1 && text(op, "operationId").to_lowercase() == words[0];
    if let Some((path, m, op)) = all().find(|(_, _, op)| named(op)) {
        return vec![(m.to_uppercase(), path, op)];
    }
    all()
        .filter(|(path, m, op)| {
            let all = format!(
                "{m} {path} {} {} {}",
                text(op, "operationId"),
                text(op, "summary"),
                op["tags"]
            );
            let all = all.to_lowercase();
            words.iter().all(|w| all.contains(w.as_str()))
        })
        .map(|(path, m, op)| (m.to_uppercase(), path.as_str(), op))
        .collect()
}

/// A schema as a short model of what to write.
fn model(api: &Value, schema: &Value, depth: usize) -> Value {
    if let Some(name) = schema["$ref"].as_str().and_then(|r| r.rsplit('/').next()) {
        if depth == 0 {
            return json!(name);
        }
        return model(api, &api["components"]["schemas"][name], depth - 1);
    }
    for of in ["oneOf", "anyOf", "allOf"] {
        if let Some(first) = rows(&schema[of]).iter().find(|s| s["type"] != "null") {
            return model(api, first, depth);
        }
    }
    if let Some(all) = schema["enum"].as_array() {
        let all: Vec<&str> = all.iter().filter_map(Value::as_str).collect();
        return json!(all.join(" | "));
    }
    if let Some(fields) = schema["properties"].as_object() {
        let required = rows(&schema["required"]);
        let fields: Map<String, Value> = fields
            .iter()
            .map(|(name, field)| {
                let must = required.iter().any(|r| r == name.as_str());
                (
                    if must { name.clone() } else { format!("{name}?") },
                    model(api, field, depth),
                )
            })
            .collect();
        return Value::Object(fields);
    }
    if schema["items"].is_object() {
        return json!([model(api, &schema["items"], depth)]);
    }
    match &schema["type"] {
        Value::Array(of) => of.iter().find(|t| *t != "null").cloned().unwrap_or(Value::Null),
        Value::Null => json!("any"),
        one => one.clone(),
    }
}

pub async fn find(client: &mut Client, words: &[String], out: Out) -> Result<()> {
    let api = client.get("/api/openapi.json").await?;
    let found = matching(&api, words);
    ensure!(!found.is_empty(), "no operation has these words");
    let title = |op: &Value| short(text(op, "summary"), 80);
    if let [(m, path, op)] = found.as_slice() {
        println!(
            "{} {}\n{}",
            out.ink.bold(m),
            clean(path),
            clean(text(op, "summary"))
        );
        for p in rows(&op["parameters"]) {
            let must = if p["required"] == true { "" } else { "?" };
            let about = short(text(p, "description"), 100);
            println!(
                "  {} {}{must}  {about}",
                clean(text(p, "in")),
                clean(text(p, "name"))
            );
        }
        if let Some((kind, content)) = op["requestBody"]["content"]
            .as_object()
            .and_then(|c| c.iter().next())
        {
            println!(
                "Sends {}:\n{}",
                clean(kind),
                json_text(&model(&api, &content["schema"], 3))
            );
        }
        return Ok(());
    }
    let mut table = vec![vec![
        "CALL".to_owned(),
        "PATH".into(),
        "NAME".into(),
        "WHAT".into(),
    ]];
    table.extend(
        found
            .iter()
            .map(|(m, path, op)| vec![m.clone(), clean(path), clean(text(op, "operationId")), title(op)]),
    );
    print!("{}", columns(&table, out.ink));
    eprintln!(
        "{}",
        out.ink
            .quiet("Words that leave only one show what it takes. To call one: bragnan api GET /tasks")
    );
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_path_stays_on_the_instance() {
        assert_eq!(full("/tasks?limit=1").unwrap(), "/api/v1/tasks?limit=1");
        assert_eq!(full("/api/openapi.json").unwrap(), "/api/openapi.json");
        for bad in [
            "//evil.example/x",
            "https://evil.example",
            "@evil.example",
            "tasks",
        ] {
            assert!(full(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn an_operation_is_found_with_what_it_takes() {
        let api: Value = serde_json::from_str(include_str!("../../../packages/sdk/openapi.json")).unwrap();
        let words = |w: &str| w.split(' ').map(str::to_owned).collect::<Vec<_>>();
        let found = matching(&api, &words("startRun"));
        assert_eq!(found.len(), 1, "{found:?}");
        let sent = &found[0].2["requestBody"]["content"]["application/json"]["schema"];
        let sent = model(&api, sent, 3);
        assert_eq!(sent["text"], "string");
        assert_eq!(sent["model?"]["provider_id"], "string");
        assert!(matching(&api, &words("nothing_like_this")).is_empty());
    }
}

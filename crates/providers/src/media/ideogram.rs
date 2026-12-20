//! Ideogram: its images, and the videos of others.
//! Docs: developer.ideogram.ai/v2/ideogram-api.

use bragnan_net::reqwest::multipart::{Form as Parts, Part};
use serde_json::{Map, Value, json};

use super::{
    Creation, Progress, Started, Task, Wire, Wish, files, fit, nothing, shelf, started_task, text_at,
};
use crate::{CreateRequest, ErrorKind, ProviderError};

/// A price asked for and not a request run: free, and refused to a wrong key.
pub(super) async fn check_key(w: &Wire<'_>) -> Result<(), ProviderError> {
    let body = json!({ "prompt": "a boat" });
    w.post("v2/image/generate/ideogram-4-6?dry_run=true", &body)
        .await
        .map(drop)
}

/// The request as a form: pictures are only taken as files.
fn form(req: &CreateRequest, fields: &Map<String, Value>) -> Result<Parts, ProviderError> {
    let mut parts = Parts::new();
    for (name, v) in fields {
        parts = match v {
            Value::String(s) => parts.text(name.clone(), s.clone()),
            v => parts.text(name.clone(), v.to_string()),
        };
    }
    let name = match req.wish {
        Wish::Video { .. } => "image",
        _ => "images",
    };
    for p in req.wish.pictures() {
        let part = Part::bytes(p.bytes.clone())
            .file_name(p.file_name())
            .mime_str(&p.mime)
            .map_err(|_| ProviderError::new(ErrorKind::BadRequest, "unreadable picture"))?;
        parts = parts.part(name, part);
    }
    Ok(parts)
}

async fn send(
    w: &Wire<'_>,
    req: &CreateRequest,
    fields: &Map<String, Value>,
    path: &str,
) -> Result<Value, ProviderError> {
    if req.wish.pictures().is_empty() {
        w.post(path, &Value::Object(fields.clone())).await
    } else {
        w.post_form(path, form(req, fields)?).await
    }
}

pub(super) async fn create(w: &Wire<'_>, req: &CreateRequest) -> Result<Started, ProviderError> {
    let pictured = !req.wish.pictures().is_empty();
    let way = shelf::way(w.kind, &req.model, pictured)?;
    let mut fields = way.form().fill(&req.wish, fit::data_url)?.body;
    fields.remove("images");
    if fields.remove("image").is_some() {
        // The video takes the frame of its first image; some models refuse another one.
        fields.remove("aspect_ratio");
    }
    if matches!(req.wish, Wish::Image { .. }) {
        // To find it again after an interruption. Videos are always followed.
        fields.insert("async".into(), json!(true));
    }
    let quote = send(w, req, &fields, &format!("{}?dry_run=true", way.path)).await?;
    let mut task = started_task(req, &send(w, req, &fields, &way.path).await?, "/generation_id")?;
    task.more = json!({ "usd_micros": quote.get("usd_micros") });
    Ok(Started::Working(task))
}

pub(super) async fn follow(w: &Wire<'_>, task: &Task) -> Result<Progress, ProviderError> {
    let v = w.get(&format!("v2/generations/{}", task.id)).await?;
    match v.get("status").and_then(Value::as_str) {
        Some("pending") => Ok(Progress::Working(None)),
        Some("completed") => {
            let made = v.get("data").and_then(Value::as_array);
            // An image its own filter held back has no address.
            let urls = made
                .into_iter()
                .flatten()
                .filter_map(|o| text_at(o, "/url"))
                .filter(|u| !u.is_empty());
            let mut made = files(urls.map(Creation::url).collect(), None)?;
            made.usd_micros = v
                .get("usage_cost_usd_micros")
                .and_then(Value::as_i64)
                .or_else(|| task.more.get("usd_micros")?.as_i64());
            Ok(Progress::Done(made))
        }
        _ => Err(nothing(text_at(&v, "/failure_reason"))),
    }
}

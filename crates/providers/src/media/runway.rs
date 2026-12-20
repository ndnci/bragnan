//! Runway: its own models and those of others, for images, videos, music and sound effects.
//! Docs: docs.dev.runwayml.com/api, docs.dev.runwayml.com/openapi.json.

use serde_json::{Value, json};

use super::{
    Creation, Progress, Started, Task, Wire, files, fit, nothing, shelf, started_task, tasks, text_at,
};
use crate::{CreateRequest, ProviderError};

/// A credit is one US cent.
const CREDIT: f64 = 10_000.0;

pub(super) async fn check_key(w: &Wire<'_>) -> Result<(), ProviderError> {
    w.get("v1/organization").await.map(drop)
}

pub(super) async fn create(w: &Wire<'_>, req: &CreateRequest) -> Result<Started, ProviderError> {
    let way = shelf::way(w.kind, &req.model, !req.wish.pictures().is_empty())?;
    let mut filled = way.form().fill(&req.wish, fit::data_url)?;
    filled.body.insert("model".into(), json!(req.model));
    let body = Value::Object(filled.body);
    tasks(&req.model, req.wish.count().div_ceil(filled.makes), || async {
        started_task(req, &w.post(&way.path, &body).await?, "/id")
    })
    .await
}

pub(super) async fn follow(w: &Wire<'_>, task: &Task) -> Result<Progress, ProviderError> {
    let v = w.get(&format!("v1/tasks/{}", task.id)).await?;
    match v.get("status").and_then(Value::as_str) {
        Some("PENDING" | "THROTTLED" | "RUNNING") => {
            let done = v.get("progress").and_then(Value::as_f64);
            Ok(Progress::Working(done.map(|p| (p.clamp(0.0, 1.0) * 100.0) as u8)))
        }
        Some("SUCCEEDED") => {
            let out = v.get("output").and_then(Value::as_array);
            let out = out.into_iter().flatten().filter_map(Value::as_str);
            let mut made = files(out.map(Creation::url).collect(), None)?;
            let credits = v.pointer("/cost/credits").and_then(Value::as_f64);
            made.usd_micros = credits.map(|c| (c * CREDIT).ceil() as i64);
            Ok(Progress::Done(made))
        }
        _ => Err(nothing(text_at(&v, "/failure"))),
    }
}

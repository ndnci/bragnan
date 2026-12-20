//! Luma: the Uni images and the Ray videos.
//! Docs: docs.agents.lumalabs.ai.

use serde_json::{Map, Value, json};

use super::fit::Shown;
use super::{
    Creation, Progress, Started, Task, Wire, Wish, files, nothing, shelf, started_task, tasks, text_at,
};
use crate::{CreateRequest, ProviderError};

pub(super) async fn check_key(w: &Wire<'_>) -> Result<(), ProviderError> {
    w.get("credits").await.map(drop)
}

pub(super) async fn create(w: &Wire<'_>, req: &CreateRequest) -> Result<Started, ProviderError> {
    let way = shelf::way(w.kind, &req.model, !req.wish.pictures().is_empty())?;
    let filled = way.form().fill(&req.wish, |p| Shown {
        text: p.base64(),
        object: json!({ "data": p.base64(), "media_type": p.mime }),
    })?;
    let mut body = filled.body;
    body.insert("model".into(), json!(req.model));
    if matches!(req.wish, Wish::Video { .. }) {
        let mut film = Map::new();
        film.insert("resolution".into(), json!("720p"));
        if let Some(first) = body.remove("start_frame") {
            film.insert("start_frame".into(), first);
            // A first image is only taken by videos of five seconds.
            body.insert("duration".into(), json!("5s"));
        }
        if let Some(d) = body.remove("duration") {
            film.insert("duration".into(), d);
        }
        body.insert("type".into(), json!("video"));
        body.insert("video".into(), Value::Object(film));
    } else {
        body.insert("output_format".into(), json!("png"));
        // One picture is changed; several are taken after.
        let alone = body
            .get("image_ref")
            .and_then(Value::as_array)
            .filter(|l| l.len() == 1)
            .map(|l| l[0].clone());
        if let Some(source) = alone {
            body.remove("image_ref");
            body.insert("source".into(), source);
            body.insert("type".into(), json!("image_edit"));
        } else {
            body.insert("type".into(), json!("image"));
        }
    }
    let body = Value::Object(body);
    tasks(&req.model, req.wish.count().div_ceil(filled.makes), || async {
        started_task(req, &w.post(&way.path, &body).await?, "/id")
    })
    .await
}

pub(super) async fn follow(w: &Wire<'_>, task: &Task) -> Result<Progress, ProviderError> {
    let v = w.get(&format!("generations/{}", task.id)).await?;
    match v.get("state").and_then(Value::as_str) {
        Some("queued" | "processing") => Ok(Progress::Working(None)),
        Some("completed") => {
            let out = v.get("output").and_then(Value::as_array);
            let out = out.into_iter().flatten().filter_map(|o| text_at(o, "/url"));
            files(out.map(Creation::url).collect(), None).map(Progress::Done)
        }
        _ => Err(nothing(text_at(&v, "/failure_reason"))),
    }
}

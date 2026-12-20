//! MiniMax: the H3 images and videos (its music is closed to new accounts).
//! Docs: platform.minimax.io/docs/api-reference.

use serde_json::{Value, json};

use super::fit::Shown;
use super::{
    Creation, Progress, Started, Task, Wire, Wish, files, nothing, openai, shelf, started_task, text_at,
};
use crate::{CreateRequest, ProviderError};

pub(super) async fn create(w: &Wire<'_>, req: &CreateRequest) -> Result<Started, ProviderError> {
    let way = shelf::way(w.kind, &req.model, !req.wish.pictures().is_empty())?;
    let mut body = way
        .form()
        .fill(&req.wish, |p| Shown {
            text: p.data_url(),
            object: json!({ "image_url": p.data_url() }),
        })?
        .body;
    body.insert("model".into(), json!(req.model));
    if let Wish::Video { from, .. } = &req.wish {
        let words = body.remove("prompt").unwrap_or_default();
        let mut content = vec![json!({ "type": "text", "text": words })];
        body.remove("start_frame");
        if let Some(p) = from {
            content.push(json!({
                "type": "image_url",
                "image_url": { "url": p.data_url() },
                "role": "first_frame",
            }));
            // The frame of the picture.
            body.insert("ratio".into(), json!("adaptive"));
        }
        body.insert("content".into(), Value::Array(content));
        // Every model of the family films in it.
        body.insert("resolution".into(), json!("768P"));
        body.entry("duration").or_insert(json!(5));
        let v = w.post(&way.path, &Value::Object(body)).await?;
        return started_task(req, &v, "/task_id").map(Started::Working);
    }
    body.insert("response_format".into(), json!("b64_json"));
    if body.contains_key("aspect_ratio") {
        // Four times the pixels, and the price, unless told.
        body.insert("area".into(), json!("1K"));
    } else {
        body.insert("size".into(), json!("1024x1024"));
    }
    let path = if body.contains_key("images") {
        // The frame of the picture.
        body.remove("size");
        "images/edits"
    } else {
        &way.path
    };
    let v = w.post(path, &Value::Object(body)).await?;
    let mut made = files(openai::images(&v)?, text_at(&v, "/data/0/error/message"))?;
    made.usage = openai::usage(&v);
    Ok(Started::Done(made))
}

pub(super) async fn follow(w: &Wire<'_>, task: &Task) -> Result<Progress, ProviderError> {
    let v = w
        .get(&format!("../v2/query/video_generation/{}", task.id))
        .await?;
    match text_at(&v, "/task/status") {
        Some("queued" | "running") => Ok(Progress::Working(None)),
        Some("succeeded") => {
            let made = text_at(&v, "/task/content/url").map(Creation::url);
            files(made.into_iter().collect(), None).map(Progress::Done)
        }
        _ => Err(nothing(text_at(&v, "/task/error/message"))),
    }
}

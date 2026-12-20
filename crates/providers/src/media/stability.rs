//! Stability AI: music and sound effects (its images and videos are no longer offered).
//! Docs: docs.stability.ai/api-reference/stable-audio/text-to-audio.

use bragnan_net::reqwest::multipart::Form as Parts;
use serde_json::Value;

use super::{Created, Progress, Started, Task, Wire, fit, shelf, started_task};
use crate::{CreateRequest, ProviderError};

pub(super) async fn check_key(w: &Wire<'_>) -> Result<(), ProviderError> {
    w.get("v1/user/balance").await.map(drop)
}

pub(super) async fn create(w: &Wire<'_>, req: &CreateRequest) -> Result<Started, ProviderError> {
    let way = shelf::way(w.kind, &req.model, false)?;
    let filled = way.form().fill(&req.wish, fit::data_url)?;
    let mut form = Parts::new()
        .text("model", req.model.clone())
        .text("output_format", "mp3");
    for (name, v) in filled.body {
        form = form.text(
            name,
            match v {
                Value::String(s) => s,
                v => v.to_string(),
            },
        );
    }
    if req.model == "stable-audio-3" {
        return started_task(req, &w.post_form(&way.path, form).await?, "/id").map(Started::Working);
    }
    // The earlier model answers with the file itself.
    let file = w.post_form_for_file(&way.path, form).await?;
    Ok(Started::Done(Created::of(vec![file])))
}

pub(super) async fn follow(w: &Wire<'_>, task: &Task) -> Result<Progress, ProviderError> {
    let (status, file) = w
        .get_file(&format!("v2beta/audio/results/{}", task.id), "audio/*")
        .await?;
    Ok(if status == 202 {
        Progress::Working(None)
    } else {
        Progress::Done(Created::of(vec![file]))
    })
}

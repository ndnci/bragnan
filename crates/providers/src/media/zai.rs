//! Z.AI: GLM images and CogVideoX videos.
//! Docs: docs.z.ai/api-reference/image, docs.z.ai/api-reference/video.

use serde_json::{Value, json};

use super::{
    Progress, Started, Task, Wire, files, fit, found_in, nothing, shelf, started_task, tasks, text_at,
};
use crate::{CreateRequest, ProviderError};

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
    let v = w.get(&format!("async-result/{}", task.id)).await?;
    match text_at(&v, "/task_status") {
        Some("PROCESSING") => Ok(Progress::Working(None)),
        Some("SUCCESS") => files(found_in(&v), None).map(Progress::Done),
        _ => Err(nothing(None)),
    }
}

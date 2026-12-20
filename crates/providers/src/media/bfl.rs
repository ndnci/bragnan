//! Black Forest Labs: the FLUX models.
//! Docs: docs.bfl.ai/api_integration/integration_guidelines, api.bfl.ai/openapi.json.

use serde_json::{Value, json};

use super::fit::Shown;
use super::{Creation, Progress, Started, Task, Wire, files, nothing, percent, shelf, tasks, text_at};
use crate::{CreateRequest, ErrorKind, ProviderError};

/// A credit is one US cent.
const CREDIT: f64 = 10_000.0;

pub(super) async fn check_key(w: &Wire<'_>) -> Result<(), ProviderError> {
    w.get("v1/credits").await.map(drop)
}

pub(super) async fn create(w: &Wire<'_>, req: &CreateRequest) -> Result<Started, ProviderError> {
    let pictures = req.wish.pictures();
    let way = shelf::way(w.kind, &req.model, !pictures.is_empty())?;
    let mut filled = way.form().fill(&req.wish, |p| Shown {
        text: p.base64(),
        object: Value::Null,
    })?;
    // A FLUX 3.1 edit keeps the frame of the picture unless another one is asked for.
    if pictures.is_empty() && req.model == "flux-3.1-image" {
        filled.body.insert("output_format".into(), json!("png"));
    }
    tasks(&req.model, req.wish.count().div_ceil(filled.makes), || async {
        let v = w.post(&way.path, &Value::Object(filled.body.clone())).await?;
        let (Some(id), Some(url)) = (text_at(&v, "/id"), text_at(&v, "/polling_url")) else {
            return Err(ProviderError::new(ErrorKind::Protocol, "no task in the answer"));
        };
        Ok(Task {
            model: req.model.clone(),
            id: id.into(),
            more: json!({ "url": url, "cost": v.get("cost") }),
        })
    })
    .await
}

pub(super) async fn follow(w: &Wire<'_>, task: &Task) -> Result<Progress, ProviderError> {
    let url =
        text_at(&task.more, "/url").ok_or_else(|| ProviderError::new(ErrorKind::Protocol, "unknown task"))?;
    let v = w.get_given(url).await?;
    match v.get("status").and_then(Value::as_str) {
        Some("Pending" | "Reasoning" | "Generating") => {
            Ok(Progress::Working(percent(v.get("progress")).filter(|p| *p > 1)))
        }
        Some("Ready") => {
            let made = text_at(&v, "/result/sample").map(Creation::url);
            let mut made = files(made.into_iter().collect(), None)?;
            let cost = v
                .get("cost")
                .and_then(Value::as_f64)
                .or_else(|| task.more.get("cost")?.as_f64());
            made.usd_micros = cost.map(|c| (c * CREDIT).ceil() as i64);
            Ok(Progress::Done(made))
        }
        status => Err(nothing(status)),
    }
}

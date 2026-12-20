//! xAI: images answer at once, videos are followed.
//! Docs: docs.x.ai/developers/rest-api-reference/inference/images, /videos.

use serde_json::{Value, json};

use super::{Created, Creation, Progress, Shape, Started, Task, Wire, Wish, files, nothing, openai};
use crate::{CreateRequest, ErrorKind, ProviderError};

/// 10,000,000,000 ticks are one US dollar.
fn cost(v: &Value) -> Option<i64> {
    let ticks = v.pointer("/usage/cost_in_usd_ticks")?.as_i64()?;
    Some(ticks.div_euclid(10_000))
}

pub(super) async fn create(w: &Wire<'_>, req: &CreateRequest) -> Result<Started, ProviderError> {
    match &req.wish {
        Wish::Image {
            prompt,
            count,
            shape,
            from,
            ..
        } => {
            let mut body = json!({
                "model": req.model, "prompt": prompt, "n": count, "response_format": "b64_json",
            });
            if let Some(s) = shape {
                body["aspect_ratio"] = json!(s.ratio());
            }
            let path = match from.as_slice() {
                [] => "images/generations",
                [one] => {
                    body["image"] = json!({ "url": one.data_url(), "type": "image_url" });
                    "images/edits"
                }
                many => {
                    body["images"] = many.iter().map(|p| json!({ "url": p.data_url() })).collect();
                    "images/edits"
                }
            };
            let v = w.post(path, &body).await?;
            let mut made = files(openai::images(&v)?, None)?;
            made.usd_micros = cost(&v);
            Ok(Started::Done(made))
        }
        Wish::Video {
            prompt,
            seconds,
            shape,
            from,
        } => {
            let mut body = json!({ "model": req.model, "prompt": prompt, "resolution": "720p" });
            if let Some(s) = seconds {
                body["duration"] = json!((*s).clamp(1, 15));
            }
            match from {
                Some(p) => body["image"] = json!({ "url": p.data_url() }),
                None => body["aspect_ratio"] = json!(shape.unwrap_or(Shape::Wide).ratio()),
            }
            let v = w.post("videos/generations", &body).await?;
            let id = v
                .get("request_id")
                .and_then(Value::as_str)
                .ok_or_else(|| ProviderError::new(ErrorKind::Protocol, "no task in the answer"))?;
            Ok(Started::Working(Task {
                model: req.model.clone(),
                id: id.into(),
                more: Value::Null,
            }))
        }
        other => Err(ProviderError::unsupported(w.kind, other.model_use().as_str())),
    }
}

pub(super) async fn follow(w: &Wire<'_>, task: &Task) -> Result<Progress, ProviderError> {
    let v = w.get(&format!("videos/{}", task.id)).await?;
    match v.get("status").and_then(Value::as_str) {
        Some("pending") => Ok(Progress::Working(super::percent(v.get("progress")))),
        Some("done") => {
            let url = v
                .pointer("/video/url")
                .and_then(Value::as_str)
                .filter(|u| !u.is_empty())
                .ok_or_else(|| nothing(Some("refused by the service's rules")))?;
            Ok(Progress::Done(Created {
                usd_micros: cost(&v),
                ..Created::of(vec![Creation::url(url)])
            }))
        }
        _ => Err(nothing(v.pointer("/error/message").and_then(Value::as_str))),
    }
}

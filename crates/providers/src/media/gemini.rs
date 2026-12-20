//! Google Gemini: images and music answer at once, videos are followed.
//! Docs: aistudio.google.com/docs/image-generation, /docs/omni, /docs/background-execution,
//! /docs/music-generation.

use serde_json::{Value, json};

use super::{Created, Creation, Progress, Shape, Started, Task, Wire, Wish, files, nothing};
use crate::{CreateRequest, ErrorKind, ProviderError, Usage};

/// Files given inside the parts of an answer, thoughts left out.
fn inline(v: &Value) -> Result<Vec<Creation>, ProviderError> {
    let mut out = Vec::new();
    for part in v
        .pointer("/candidates/0/content/parts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|p| p.get("thought").and_then(Value::as_bool) != Some(true))
    {
        if let Some(data) = part.pointer("/inlineData/data").and_then(Value::as_str) {
            let mime = part.pointer("/inlineData/mimeType").and_then(Value::as_str);
            out.push(Creation::base64(data, mime)?);
        }
    }
    Ok(out)
}

fn refusal(v: &Value) -> Option<&str> {
    v.pointer("/promptFeedback/blockReason")
        .or_else(|| v.pointer("/candidates/0/finishReason"))
        .and_then(Value::as_str)
        .filter(|r| *r != "STOP")
}

async fn generate(w: &Wire<'_>, model: &str, body: &Value) -> Result<Created, ProviderError> {
    let v = w.post(&format!("models/{model}:generateContent"), body).await?;
    let mut made = files(inline(&v)?, refusal(&v))?;
    let n = |k: &str| v.pointer(k).and_then(Value::as_u64).unwrap_or(0);
    made.usage = Usage {
        input_tokens: n("/usageMetadata/promptTokenCount"),
        output_tokens: n("/usageMetadata/candidatesTokenCount"),
        ..Usage::default()
    };
    Ok(made)
}

pub(super) async fn create(w: &Wire<'_>, req: &CreateRequest) -> Result<Started, ProviderError> {
    match &req.wish {
        Wish::Image {
            prompt,
            count,
            shape,
            from,
            transparent,
        } => {
            let mut parts: Vec<Value> = from
                .iter()
                .map(|p| json!({ "inlineData": { "mimeType": p.mime, "data": p.base64() } }))
                .collect();
            parts.push(json!({ "text": prompt }));
            let mut config = json!({ "responseModalities": ["TEXT", "IMAGE"] });
            if let Some(s) = shape {
                config["imageConfig"]["aspectRatio"] = json!(s.ratio());
            }
            if *transparent {
                config["imageConfig"]["background"] = json!("TRANSPARENT");
            }
            let body = json!({ "contents": [{ "parts": parts }], "generationConfig": config });
            super::several(*count, || generate(w, &req.model, &body))
                .await
                .map(Started::Done)
        }
        Wish::Music { .. } => {
            let body = json!({ "contents": [{ "parts": [{ "text": super::told(&req.wish) }] }] });
            generate(w, &req.model, &body).await.map(Started::Done)
        }
        Wish::Video {
            prompt,
            seconds,
            shape,
            from,
        } => {
            let input = match from {
                Some(p) => json!([
                    { "type": "image", "data": p.base64(), "mime_type": p.mime },
                    { "type": "text", "text": prompt },
                ]),
                None => json!(prompt),
            };
            let mut format = json!({
                "type": "video",
                "aspect_ratio": shape.unwrap_or(Shape::Wide).film_ratio(),
            });
            if let Some(s) = seconds {
                format["duration"] = json!(format!("{}s", (*s).clamp(3, 15)));
            }
            let body = json!({
                "model": req.model, "input": input, "response_format": format, "background": true,
            });
            let v = w.post("interactions", &body).await?;
            let id = v
                .get("id")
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
    let v = w.get_long(&format!("interactions/{}", task.id)).await?;
    let said = v.pointer("/errors/0/message").and_then(Value::as_str);
    match v.get("status").and_then(Value::as_str) {
        Some("in_progress") => Ok(Progress::Working(None)),
        Some("completed") => {
            let mut out = Vec::new();
            for c in v
                .get("steps")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter(|s| s.get("type").and_then(Value::as_str) == Some("model_output"))
                .filter_map(|s| s.get("content").and_then(Value::as_array))
                .flatten()
                .filter(|c| c.get("type").and_then(Value::as_str) == Some("video"))
            {
                let text = |k: &str| c.get(k).and_then(Value::as_str);
                if let Some(data) = text("data") {
                    out.push(Creation::base64(data, text("mime_type"))?);
                } else if let Some(uri) = text("uri") {
                    out.push(Creation::own_url(uri));
                }
            }
            let mut made = files(out, said)?;
            let n = |k: &str| v.pointer(k).and_then(Value::as_u64).unwrap_or(0);
            made.usage = Usage {
                input_tokens: n("/usage/total_input_tokens"),
                output_tokens: n("/usage/total_output_tokens"),
                ..Usage::default()
            };
            Ok(Progress::Done(made))
        }
        other => Err(nothing(said.or(other))),
    }
}

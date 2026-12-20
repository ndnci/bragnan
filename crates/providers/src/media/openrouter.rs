//! OpenRouter: one key for the images, videos and music of many.
//! Docs: openrouter.ai/docs/guides/overview/multimodal/image-generation, /video-generation, /audio.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use super::{
    Created, Creation, Progress, Source, Started, Task, Wire, Wish, files, nothing, openai, usd_micros,
};
use crate::sse::SseParser;
use crate::{CreateRequest, ErrorKind, ProviderError};

fn cost(v: &Value) -> Option<i64> {
    usd_micros(v.pointer("/usage/cost"))
}

fn picture(url: String) -> Value {
    json!({ "type": "image_url", "image_url": { "url": url } })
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
            let mut body = json!({ "model": req.model, "prompt": prompt });
            // A model refuses what it does not know: only what was asked for is sent.
            if *count > 1 {
                body["n"] = json!(count);
            }
            if let Some(s) = shape {
                body["aspect_ratio"] = json!(s.ratio());
            }
            if *transparent {
                body["background"] = json!("transparent");
            }
            if !from.is_empty() {
                body["input_references"] = from.iter().map(|p| picture(p.data_url())).collect();
            }
            let v = w.post("images", &body).await?;
            let mut made = files(openai::images(&v)?, None)?;
            made.usage = openai::usage(&v);
            made.usd_micros = cost(&v);
            Ok(Started::Done(made))
        }
        Wish::Video {
            prompt,
            seconds,
            shape,
            from,
        } => {
            let mut body = json!({ "model": req.model, "prompt": prompt });
            if let Some(s) = seconds {
                body["duration"] = json!(s);
            }
            if let Some(s) = shape {
                body["aspect_ratio"] = json!(s.ratio());
            }
            if let Some(p) = from {
                let mut first = picture(p.data_url());
                first["frame_type"] = json!("first_frame");
                body["frame_images"] = json!([first]);
            }
            let v = w.post("videos", &body).await?;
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
        Wish::Music { .. } => {
            let body = json!({
                "model": req.model,
                "modalities": ["audio", "text"],
                "stream": true,
                "messages": [{ "role": "user", "content": super::told(&req.wish) }],
            });
            let answer = w.post_for_file("chat/completions", &body).await?;
            let Source::Bytes(stream) = answer.source else {
                return Err(nothing(None));
            };
            heard(&stream).map(Started::Done)
        }
        other => Err(ProviderError::unsupported(w.kind, other.model_use().as_str())),
    }
}

/// The audio of a streamed answer: each chunk is encoded on its own.
fn heard(stream: &[u8]) -> Result<Created, ProviderError> {
    let unreadable = || ProviderError::new(ErrorKind::Protocol, "unreadable audio in the answer");
    let mut parser = SseParser::default();
    let mut events = Vec::new();
    for line in stream
        .split_inclusive(|b| *b == b'\n')
        .chain([b"\n\n".as_slice()])
    {
        events.extend(parser.push(line).map_err(|()| unreadable())?);
    }
    let (mut audio, mut usd, mut why) = (Vec::new(), None, None);
    for (_, data) in events {
        let Ok(v) = serde_json::from_str::<Value>(&data) else {
            continue;
        };
        if let Some(part) = v.pointer("/choices/0/delta/audio/data").and_then(Value::as_str) {
            audio.extend(STANDARD.decode(part).map_err(|_| unreadable())?);
        }
        usd = cost(&v).or(usd);
        why = v
            .pointer("/error/message")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or(why);
    }
    if audio.is_empty() {
        return Err(nothing(why.as_deref()));
    }
    Ok(Created {
        usd_micros: usd,
        ..Created::of(vec![Creation {
            mime: None,
            source: Source::Bytes(audio),
        }])
    })
}

pub(super) async fn follow(w: &Wire<'_>, task: &Task) -> Result<Progress, ProviderError> {
    let v = w.get(&format!("videos/{}", task.id)).await?;
    match v.get("status").and_then(Value::as_str) {
        Some("pending" | "in_progress") => Ok(Progress::Working(super::percent(v.get("progress")))),
        Some("completed") => {
            let list = |k: &str| v.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
            let found = list("unsigned_urls")
                .iter()
                .filter_map(Value::as_str)
                .map(Creation::own_url)
                .collect();
            let mut made = files(found, None)?;
            made.usd_micros = cost(&v);
            Ok(Progress::Done(made))
        }
        _ => Err(nothing(v.get("error").and_then(Value::as_str))),
    }
}

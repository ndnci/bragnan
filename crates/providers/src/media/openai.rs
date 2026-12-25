//! The OpenAI images and speech API, also spoken by servers of one's own and, with differences,
//! by several services.
//! Docs: developers.openai.com/api/docs/guides/image-generation, /api/reference/resources/images.

use bragnan_net::reqwest::multipart;
use serde_json::{Map, Value, json};

use super::{Created, Creation, Picture, Shape, Started, Wire, Wish, files};
use crate::{CreateRequest, ErrorKind, ProviderError, ProviderKind, Usage, retired};

/// A voice every OpenAI speech model has.
const VOICE: &str = "alloy";

fn size(shape: Shape) -> &'static str {
    match shape {
        Shape::Square => "1024x1024",
        Shape::Landscape => "1536x1024",
        Shape::Portrait => "1024x1536",
        Shape::Wide => "1536x864",
        Shape::Tall => "864x1536",
    }
}

/// The images of `{"data": [{"b64_json"} | {"url"}]}`.
pub(super) fn images(v: &Value) -> Result<Vec<Creation>, ProviderError> {
    let mut out = Vec::new();
    for item in v.get("data").and_then(Value::as_array).into_iter().flatten() {
        let text = |k: &str| item.get(k).and_then(Value::as_str).filter(|s| !s.is_empty());
        let mime = text("mime_type").or_else(|| text("media_type"));
        if let Some(data) = text("b64_json") {
            out.push(Creation::base64(data, mime)?);
        } else if let Some(url) = text("url") {
            out.push(Creation::url(url));
        }
    }
    Ok(out)
}

pub(super) fn usage(v: &Value) -> Usage {
    let n = |names: [&str; 2]| {
        names
            .iter()
            .find_map(|k| v.pointer(k).and_then(Value::as_u64))
            .unwrap_or(0)
    };
    Usage {
        input_tokens: n(["/usage/input_tokens", "/usage/prompt_tokens"]),
        output_tokens: n(["/usage/output_tokens", "/usage/completion_tokens"]),
        ..Usage::default()
    }
}

/// The body of an edit: pictures inline, as data addresses.
fn pictures(from: &[Picture]) -> Value {
    from.iter()
        .map(|p| json!({ "image_url": p.data_url() }))
        .collect()
}

/// A change sent as a form with the picture as a file, the only way DeepInfra takes one.
async fn edit_as_form(
    w: &Wire<'_>,
    body: Map<String, Value>,
    from: &[Picture],
) -> Result<Started, ProviderError> {
    let [one] = from else {
        return Err(ProviderError::new(
            ErrorKind::BadRequest,
            "this service starts from 1 picture at most",
        ));
    };
    let mut form = multipart::Form::new();
    for (name, v) in body {
        form = form.text(
            name,
            match v {
                Value::String(s) => s,
                v => v.to_string(),
            },
        );
    }
    let part = multipart::Part::bytes(one.bytes.clone())
        .file_name(one.file_name())
        .mime_str(&one.mime)
        .map_err(|_| ProviderError::new(ErrorKind::BadRequest, "unreadable picture"))?;
    let v = w.post_form("images/edits", form.part("image", part)).await?;
    Ok(Started::Done(files(images(&v)?, None)?))
}

pub(super) async fn create(w: &Wire<'_>, req: &CreateRequest) -> Result<Started, ProviderError> {
    let model = retired::in_service(w.kind, &req.model);
    match &req.wish {
        Wish::Image {
            prompt,
            count,
            shape,
            from,
            transparent,
        } => {
            let mut body = Map::new();
            body.insert("model".into(), json!(model));
            body.insert("prompt".into(), json!(prompt));
            body.insert("n".into(), json!(count));
            // Only the model and the words are documented by the gateway.
            if w.kind != ProviderKind::Vercel {
                if let Some(s) = shape {
                    body.insert("size".into(), json!(size(*s)));
                }
                if *transparent {
                    body.insert("background".into(), json!("transparent"));
                }
            }
            if w.kind == ProviderKind::Deepinfra && !from.is_empty() {
                return edit_as_form(w, body, from).await;
            }
            let path = if from.is_empty() {
                "images/generations"
            } else {
                body.insert("images".into(), pictures(from));
                if w.kind == ProviderKind::Openai {
                    // Nothing is kept there for a later change.
                    body.insert("store".into(), json!(false));
                }
                "images/edits"
            };
            let v = w.post(path, &Value::Object(body)).await?;
            let mut made = files(images(&v)?, None)?;
            made.usage = usage(&v);
            Ok(Started::Done(made))
        }
        Wish::Speech { text, voice } => {
            let voice = voice.as_deref().unwrap_or(VOICE);
            if retired::reads_in_chat(model) {
                let v = w
                    .post("chat/completions", &retired::request(model, text, voice))
                    .await?;
                let mut made = Created::of(vec![Creation::sent("audio/mpeg".into(), retired::spoken(&v)?)]);
                made.usage = usage(&v);
                return Ok(Started::Done(made));
            }
            let body = json!({
                "model": model,
                "input": text,
                "voice": voice,
                "response_format": "mp3",
            });
            let file = w.post_for_file("audio/speech", &body).await?;
            Ok(Started::Done(Created::of(vec![file])))
        }
        other => Err(ProviderError::unsupported(w.kind, other.model_use().as_str())),
    }
}

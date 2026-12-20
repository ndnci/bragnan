//! LocalAI, the optional service that runs models on this server (ADR-0087). Read from the source
//! of the version in crates/local-models/localai.txt: core/http/endpoints/openai (images, speech),
//! localai/video.go and the sounds of elevenlabs.

use bragnan_net::reqwest::multipart;
use serde_json::{Map, Value, json};

use super::{Created, Shape, Started, Wire, Wish, files, openai, several};
use crate::{CreateRequest, ErrorKind, ProviderError};

/// Sizes every family of models draws: sides that are multiples of 64, and few enough points for
/// a machine of one's own. Without a shape, the model's own size is used.
fn drawn(shape: Shape) -> &'static str {
    match shape {
        Shape::Square => "768x768",
        Shape::Landscape => "960x640",
        Shape::Portrait => "640x960",
        Shape::Wide => "1024x576",
        Shape::Tall => "576x1024",
    }
}

fn filmed(shape: Shape) -> &'static str {
    match shape.film_ratio() {
        "9:16" => "480x832",
        _ => "832x480",
    }
}

async fn heard(w: &Wire<'_>, body: Map<String, Value>) -> Result<Started, ProviderError> {
    let file = w.post_for_file("sound-generation", &Value::Object(body)).await?;
    Ok(Started::Done(Created::of(vec![file])))
}

pub(super) async fn create(w: &Wire<'_>, req: &CreateRequest) -> Result<Started, ProviderError> {
    let mut body = Map::new();
    let mut set = |k: &str, v: Value| body.insert(k.into(), v);
    match &req.wish {
        Wish::Image {
            prompt,
            count,
            shape,
            from,
            ..
        } => {
            if !from.is_empty() {
                return several(*count, || change(w, req)).await.map(Started::Done);
            }
            set("model", json!(req.model));
            set("prompt", json!(prompt));
            set("n", json!(count));
            set("response_format", json!("b64_json"));
            if let Some(s) = shape {
                set("size", json!(drawn(*s)));
            }
            let v = w.post("images/generations", &Value::Object(body)).await?;
            Ok(Started::Done(files(openai::images(&v)?, None)?))
        }
        Wish::Video {
            prompt,
            seconds,
            shape,
            from,
        } => {
            set("model", json!(req.model));
            set("prompt", json!(prompt));
            set("response_format", json!("b64_json"));
            if let Some(s) = seconds {
                set("seconds", json!(s.to_string()));
            }
            if let Some(s) = shape {
                set("size", json!(filmed(*s)));
            }
            if let Some(p) = from {
                set("start_image", json!(p.base64()));
            }
            // Beside the OpenAI API, not in it.
            let v = w.post("/video", &Value::Object(body)).await?;
            let mut made = openai::images(&v)?;
            for m in &mut made {
                m.mime = Some("video/mp4".into());
            }
            Ok(Started::Done(files(made, None)?))
        }
        Wish::Music {
            prompt,
            lyrics,
            seconds,
            instrumental,
        } => {
            set("model_id", json!(req.model));
            set("text", json!(prompt));
            set("caption", json!(prompt));
            set("instrumental", json!(instrumental));
            if let Some(l) = lyrics.as_ref().filter(|_| !instrumental) {
                set("lyrics", json!(l));
            }
            if let Some(s) = seconds {
                set("duration_seconds", json!(s));
            }
            heard(w, body).await
        }
        Wish::Sound { prompt, seconds } => {
            set("model_id", json!(req.model));
            set("text", json!(prompt));
            if let Some(s) = seconds {
                set("duration_seconds", json!(s));
            }
            heard(w, body).await
        }
        Wish::Speech { text, voice } => {
            set("model", json!(req.model));
            set("input", json!(text));
            // Each model has voices of its own: without one it uses its first.
            if let Some(v) = voice {
                set("voice", json!(v));
            }
            set("response_format", json!("mp3"));
            let file = w.post_for_file("audio/speech", &Value::Object(body)).await?;
            Ok(Started::Done(Created::of(vec![file])))
        }
    }
}

/// Changes pictures: sent as a form, one result per request.
async fn change(w: &Wire<'_>, req: &CreateRequest) -> Result<Created, ProviderError> {
    let Wish::Image {
        prompt, shape, from, ..
    } = &req.wish
    else {
        return Err(ProviderError::new(ErrorKind::BadRequest, "nothing to change"));
    };
    let mut form = multipart::Form::new()
        .text("model", req.model.clone())
        .text("prompt", prompt.clone())
        .text("response_format", "b64_json")
        .text("size", shape.map_or("auto", drawn));
    for p in from {
        let part = multipart::Part::bytes(p.bytes.clone())
            .file_name(p.file_name())
            .mime_str(&p.mime)
            .map_err(|_| ProviderError::new(ErrorKind::BadRequest, "unreadable picture"))?;
        form = form.part("image", part);
    }
    let v = w.post_form("images/edits", form).await?;
    files(openai::images(&v)?, None)
}

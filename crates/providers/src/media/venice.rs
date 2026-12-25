//! Venice AI: images, videos, music and sound effects of many, each with the limits its list says.
//! Docs: docs.venice.ai/api-reference/endpoint, docs.venice.ai/guides/media.

use serde_json::{Map, Value, json};

use super::fit::{Form, data_url};
use super::{
    Created, Creation, Progress, Source, Started, Task, Wire, Wish, files, nothing, started_task, tasks,
    text_at, usd_micros,
};
use crate::{CreateRequest, ErrorKind, ModelInfo, ModelUse, ProviderError, uses};

/// The models that create; those that write are in the ordinary list.
pub(crate) async fn models(w: &Wire<'_>) -> Result<Vec<ModelInfo>, ProviderError> {
    let lists = ["image", "video", "music"].map(|t| async move { w.get(&format!("models?type={t}")).await });
    let mut all = Vec::new();
    for list in futures_util::future::join_all(lists).await {
        let list = list?;
        let list = list.get("data").and_then(Value::as_array);
        all.extend(list.into_iter().flatten().filter_map(listed));
    }
    Ok(all)
}

fn listed(m: &Value) -> Option<ModelInfo> {
    let id = text_at(m, "/id")?;
    let uses = match text_at(m, "/type")? {
        "image" => vec![ModelUse::Image],
        "video" if text_at(m, "/model_spec/constraints/model_type") == Some("text-to-video") => {
            vec![ModelUse::Video]
        }
        // Voices are in the same list, and are the only ones with a price by the character.
        "music" if m.pointer("/model_spec/pricing/per_thousand_characters").is_none() => {
            let named = uses::by_name(id);
            match named.as_slice() {
                [ModelUse::Speech] => return None,
                [ModelUse::Music | ModelUse::Sound] if !id.starts_with("stable-audio") => named,
                _ => vec![ModelUse::Music, ModelUse::Sound],
            }
        }
        _ => return None,
    };
    Some(ModelInfo {
        id: id.to_owned(),
        display_name: text_at(m, "/model_spec/name").map(str::to_owned),
        context_window: None,
        uses,
        sees: None,
        ..ModelInfo::default()
    })
}

/// A field a model does not know makes it refuse the request: only those its entry names.
fn fields(made: ModelUse, about: &Value) -> Value {
    let spec = about.get("model_spec").unwrap_or(&Value::Null);
    let limits = spec.get("constraints").unwrap_or(&Value::Null);
    let find = |k: &str| {
        limits
            .get(k)
            .or_else(|| spec.get(k))
            .filter(|v| !v.is_null())
            .cloned()
    };
    let yes = |k: &str| find(k) == Some(json!(true));
    let mut props = Map::new();
    let mut required = vec!["prompt"];
    let longest = find("promptCharacterLimit").or_else(|| find("prompt_character_limit"));
    props.insert("prompt".into(), json!({ "type": "string", "maxLength": longest }));
    let ratios = find("aspect_ratios").or_else(|| find("aspectRatios"));
    if let Some(r) = ratios.filter(Value::is_array) {
        props.insert("aspect_ratio".into(), json!({ "type": "string", "enum": r }));
    } else if made == ModelUse::Image && find("widthHeightDivisor").is_some() {
        for side in ["width", "height"] {
            props.insert(side.into(), json!({ "type": "integer", "maximum": 4096 }));
        }
    }
    match made {
        ModelUse::Image => {}
        ModelUse::Video => {
            if let Some(d) = find("durations").filter(Value::is_array) {
                props.insert("duration".into(), json!({ "type": "string", "enum": d }));
                required.push("duration");
            }
            if text_at(limits, "/model_type") == Some("image-to-video") {
                props.insert("image_url".into(), json!({ "type": "string" }));
            }
        }
        _ => {
            if let Some(d) = find("duration_options").filter(Value::is_array) {
                props.insert("duration_seconds".into(), json!({ "enum": d }));
            } else if let Some(max) = find("max_duration") {
                let min = find("min_duration").unwrap_or(json!(1));
                props.insert(
                    "duration_seconds".into(),
                    json!({ "type": "integer", "minimum": min, "maximum": max }),
                );
            }
            if yes("supports_lyrics") {
                props.insert("lyrics_prompt".into(), json!({ "type": "string" }));
            }
            if yes("lyrics_required") {
                required.push("lyrics_prompt");
            }
            if yes("supports_force_instrumental") {
                props.insert("force_instrumental".into(), json!({ "type": "boolean" }));
            }
        }
    }
    json!({ "required": required, "properties": props })
}

/// The entry of a model in the public list.
async fn about(w: &Wire<'_>, list: &str, model: &str) -> Result<Value, ProviderError> {
    let v = w.get(&format!("models?type={list}")).await?;
    v.get("data")
        .and_then(Value::as_array)
        .and_then(|l| l.iter().find(|m| text_at(m, "/id") == Some(model)))
        .cloned()
        .ok_or_else(|| ProviderError::new(ErrorKind::ModelNotFound, "Venice has no such model"))
}

pub(super) async fn create(w: &Wire<'_>, req: &CreateRequest) -> Result<Started, ProviderError> {
    let made = req.wish.model_use();
    let mut model = req.model.clone();
    if let Wish::Image { prompt, from, .. } = &req.wish
        && !from.is_empty()
    {
        return edit(w, &model, prompt, from).await;
    }
    if matches!(&req.wish, Wish::Video { from: Some(_), .. }) {
        // Another model of the same family starts from a picture.
        model = model.replace("text-to-video", "image-to-video");
    }
    let list = match made {
        ModelUse::Image => "image",
        ModelUse::Video => "video",
        _ => "music",
    };
    let about = about(w, list, &model).await?;
    let fields = fields(made, &about);
    let mut body = Form::plain(&fields).fill(&req.wish, data_url)?.body;
    body.insert("model".into(), json!(model));
    if made == ModelUse::Image {
        body.insert("format".into(), json!("png"));
        body.insert("variants".into(), json!(req.wish.count()));
        let clear = about.pointer("/model_spec/constraints/supportsTransparentBackground");
        if matches!(&req.wish, Wish::Image { transparent, .. } if *transparent) && clear == Some(&json!(true))
        {
            body.insert("transparent_background".into(), json!(true));
        }
        let v = w.post("image/generate", &Value::Object(body)).await?;
        let images = v.get("images").and_then(Value::as_array);
        let images = images.into_iter().flatten().filter_map(Value::as_str);
        let images: Result<Vec<_>, _> = images.map(|d| Creation::base64(d, None)).collect();
        return files(images?, None).map(Started::Done);
    }
    let part = if made == ModelUse::Video { "video" } else { "audio" };
    let body = Value::Object(body);
    let quote = w.post(&format!("{part}/quote"), &body).await.ok();
    let usd = usd_micros(quote.as_ref().and_then(|q| q.get("quote")));
    tasks(&req.model, 1, || async {
        let v = w.post(&format!("{part}/queue"), &body).await?;
        let mut task = started_task(req, &v, "/queue_id")?;
        task.more = json!({
            "part": part, "model": model, "usd_micros": usd, "url": v.get("download_url"),
        });
        Ok(task)
    })
    .await
}

async fn edit(
    w: &Wire<'_>,
    model: &str,
    prompt: &str,
    from: &[super::Picture],
) -> Result<Started, ProviderError> {
    // The models that change pictures are in a list of their own, named after the others.
    let changes = format!("{}-edit", model.trim_end_matches("-edit"));
    about(w, "inpaint", &changes).await.map_err(|e| {
        if e.kind == ErrorKind::ModelNotFound {
            ProviderError::new(
                ErrorKind::BadRequest,
                "this model creates from a description only, not from a picture",
            )
        } else {
            e
        }
    })?;
    let model = changes;
    let file = if let [one] = from {
        let body = json!({ "model": model, "prompt": prompt, "image": one.base64() });
        w.post_for_file("image/edit", &body).await?
    } else {
        let images: Vec<String> = from.iter().map(super::Picture::base64).collect();
        let body = json!({ "modelId": model, "prompt": prompt, "images": images });
        w.post_for_file("image/multi-edit", &body).await?
    };
    Ok(Started::Done(Created::of(vec![file])))
}

pub(super) async fn follow(w: &Wire<'_>, task: &Task) -> Result<Progress, ProviderError> {
    let part = match text_at(&task.more, "/part") {
        Some(p @ ("video" | "audio")) => p,
        _ => return Err(ProviderError::new(ErrorKind::Protocol, "unknown task")),
    };
    let body = json!({ "model": text_at(&task.more, "/model"), "queue_id": task.id });
    let file = w.post_for_file(&format!("{part}/retrieve"), &body).await?;
    let done = |file: Creation| {
        Progress::Done(Created {
            usd_micros: task.more.get("usd_micros").and_then(Value::as_i64),
            ..Created::of(vec![file])
        })
    };
    if file.mime.as_deref() != Some("application/json") {
        return Ok(done(file));
    }
    let Source::Bytes(said) = &file.source else {
        return Err(nothing(None));
    };
    let said: Value = serde_json::from_slice(said).unwrap_or_default();
    match (text_at(&said, "/status"), text_at(&task.more, "/url")) {
        (Some("QUEUED" | "PROCESSING"), _) => Ok(Progress::Working(None)),
        (Some("COMPLETED"), Some(url)) => Ok(done(Creation::url(url))),
        _ => Err(nothing(text_at(&said, "/error"))),
    }
}

//! Replicate: one key for the models of many, each with the fields its schema says.
//! Docs: replicate.com/docs/topics/predictions, api.replicate.com/openapi.json.

use bragnan_net::reqwest::multipart::{Form as Parts, Part};
use serde_json::{Value, json};

use super::fit::{Form, Shown, data_url};
use super::{Creation, Picture, Progress, Started, Task, Wire, files, nothing, started_task, tasks, text_at};
use crate::{CreateRequest, ErrorKind, ModelInfo, ModelUse, ProviderError};

/// A model says nothing of what it is for: the collections of the site do.
const COLLECTIONS: [(&str, ModelUse); 3] = [
    ("text-to-image", ModelUse::Image),
    ("text-to-video", ModelUse::Video),
    ("ai-music-generation", ModelUse::Music),
];
/// Larger pictures are sent as files, as the documentation asks.
const INLINE: usize = 512 * 1024;

pub(super) async fn check_key(w: &Wire<'_>) -> Result<(), ProviderError> {
    w.get("account").await.map(drop)
}

pub(super) async fn models(w: &Wire<'_>) -> Result<Vec<ModelInfo>, ProviderError> {
    let lists =
        COLLECTIONS.map(|(slug, made)| async move { (w.get(&format!("collections/{slug}")).await, made) });
    let mut all: Vec<ModelInfo> = Vec::new();
    for (list, made) in futures_util::future::join_all(lists).await {
        let list = list?;
        for m in list.get("models").and_then(Value::as_array).into_iter().flatten() {
            let (Some(owner), Some(name)) = (text_at(m, "/owner"), text_at(m, "/name")) else {
                continue;
            };
            let id = format!("{owner}/{name}");
            match all.iter_mut().find(|k| k.id == id) {
                Some(known) => known.uses.push(made),
                None => all.push(ModelInfo {
                    id,
                    display_name: None,
                    context_window: None,
                    uses: vec![made],
                    sees: None,
                    ..ModelInfo::default()
                }),
            }
        }
    }
    Ok(all)
}

async fn upload(w: &Wire<'_>, p: &Picture) -> Result<Shown, ProviderError> {
    if p.bytes.len() <= INLINE {
        return Ok(data_url(p));
    }
    let part = Part::bytes(p.bytes.clone())
        .file_name(p.file_name())
        .mime_str(&p.mime)
        .map_err(|_| ProviderError::new(ErrorKind::BadRequest, "unreadable picture"))?;
    let v = w.post_form("files", Parts::new().part("content", part)).await?;
    let url = text_at(&v, "/urls/get")
        .ok_or_else(|| ProviderError::new(ErrorKind::Protocol, "the picture was not received"))?;
    Ok(Shown {
        text: url.to_owned(),
        object: Value::Null,
    })
}

pub(super) async fn create(w: &Wire<'_>, req: &CreateRequest) -> Result<Started, ProviderError> {
    let about = w.get(&format!("models/{}", req.model)).await?;
    let root = about
        .pointer("/latest_version/openapi_schema")
        .ok_or_else(|| ProviderError::new(ErrorKind::ModelNotFound, "this model has no version to run"))?;
    let fields = root.pointer("/components/schemas/Input").ok_or_else(|| {
        ProviderError::new(
            ErrorKind::Protocol,
            "Replicate does not say what this model takes",
        )
    })?;
    let pictures = req.wish.pictures();
    let mut shown = Vec::with_capacity(pictures.len());
    for p in pictures {
        shown.push(upload(w, p).await?);
    }
    let filled = Form { root, fields }.fill(&req.wish, |p| {
        let i = pictures.iter().position(|q| std::ptr::eq(q, p)).unwrap_or(0);
        Shown {
            text: shown[i].text.clone(),
            object: Value::Null,
        }
    })?;
    let mut body = json!({ "input": filled.body });
    // Only the models Replicate looks after run without naming a version.
    let path = if about.get("is_official").and_then(Value::as_bool) == Some(true) {
        format!("models/{}/predictions", req.model)
    } else {
        body["version"] = about
            .pointer("/latest_version/id")
            .cloned()
            .unwrap_or(Value::Null);
        "predictions".to_owned()
    };
    tasks(&req.model, req.wish.count().div_ceil(filled.makes), || async {
        started_task(req, &w.post(&path, &body).await?, "/id")
    })
    .await
}

pub(super) async fn follow(w: &Wire<'_>, task: &Task) -> Result<Progress, ProviderError> {
    let v = w.get(&format!("predictions/{}", task.id)).await?;
    match v.get("status").and_then(Value::as_str) {
        Some("starting" | "processing") => Ok(Progress::Working(None)),
        Some("succeeded") => {
            // One address or a list of them, by model.
            let out = match v.get("output") {
                Some(Value::String(url)) => vec![Creation::own_url(url)],
                Some(Value::Array(list)) => list
                    .iter()
                    .filter_map(Value::as_str)
                    .map(Creation::own_url)
                    .collect(),
                _ => vec![],
            };
            files(out, None).map(Progress::Done)
        }
        _ => Err(nothing(v.get("error").and_then(Value::as_str))),
    }
}

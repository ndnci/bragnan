//! fal: one key for the models of many, each with the fields its public schema says.
//! Docs: fal.ai/docs/api-reference/inference-api/queue, fal.ai/docs/platform-apis/v1/models.

use bragnan_net::reqwest::header::HeaderValue;
use serde_json::{Value, json};

use super::fit::{Form, data_url};
use super::{Progress, Started, Task, Wire, Wish, files, found_in, nothing, tasks, text_at, usd_micros};
use crate::{CreateRequest, ErrorKind, ModelInfo, ModelUse, ProviderError, ProviderKind, uses};

/// Files stay there for a day, the time to go on after an interruption.
const KEPT: &str = r#"{"expiration_duration_seconds": 86400}"#;
/// What of the list a person can ask for in words, and what it is for.
const LISTS: [(&str, ModelUse); 3] = [
    ("text-to-image", ModelUse::Image),
    ("text-to-video", ModelUse::Video),
    ("text-to-audio", ModelUse::Music),
];
const PAGES: usize = 4;

/// The list, the schemas and the prices are at an address of their own.
fn about(w: &Wire<'_>, path: &str) -> String {
    let own = ProviderKind::Fal.default_base_url();
    if own == Some(w.endpoint.base.as_str()) {
        format!("https://api.fal.ai/v1/{path}")
    } else {
        path.to_owned()
    }
}

pub(super) async fn check_key(w: &Wire<'_>) -> Result<(), ProviderError> {
    // The list is public; a price is only given to a key.
    let path = about(w, "models/pricing?endpoint_id=fal-ai/flux-2-pro");
    w.get(&path).await.map(drop)
}

pub(super) async fn models(w: &Wire<'_>) -> Result<Vec<ModelInfo>, ProviderError> {
    let lists = LISTS.map(|(category, made)| async move {
        let mut out = Vec::new();
        let mut next = String::new();
        for _ in 0..PAGES {
            let path = format!("models?category={category}&status=active&limit=100{next}");
            let v = w.get(&about(w, &path)).await?;
            let page = v.get("models").and_then(Value::as_array);
            out.extend(page.into_iter().flatten().filter_map(|m| listed(m, made)));
            match v.get("next_cursor").and_then(Value::as_str) {
                Some(c) if v.get("has_more").and_then(Value::as_bool) == Some(true) && plain(c) => {
                    next = format!("&cursor={c}");
                }
                _ => break,
            }
        }
        Ok::<_, ProviderError>(out)
    });
    let mut all = Vec::new();
    for list in futures_util::future::join_all(lists).await {
        all.extend(list?);
    }
    Ok(all)
}

fn plain(cursor: &str) -> bool {
    cursor
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"-_=.~".contains(&b))
}

fn listed(m: &Value, made: ModelUse) -> Option<ModelInfo> {
    let id = m.get("endpoint_id")?.as_str()?;
    // Music, sound effects and voices are in one list: the name says which.
    let uses = if made == ModelUse::Music {
        let named = uses::by_name(id);
        match named.as_slice() {
            [ModelUse::Speech] => return None,
            [ModelUse::Music | ModelUse::Sound] => named,
            _ => vec![ModelUse::Music, ModelUse::Sound],
        }
    } else {
        vec![made]
    };
    Some(ModelInfo {
        id: id.to_owned(),
        display_name: text_at(m, "/metadata/display_name").map(str::to_owned),
        context_window: None,
        uses,
        sees: None,
        ..ModelInfo::default()
    })
}

/// Where the same model starts from a picture: fal gives it an address of its own most of the time.
fn with_pictures(model: &str, video: bool) -> Vec<String> {
    if video {
        let next = model.replace("text-to-video", "image-to-video");
        if next != model {
            return vec![next];
        }
        return vec![format!("{model}/image-to-video")];
    }
    match model.strip_suffix("/text-to-image") {
        Some(base) => vec![
            format!("{base}/edit"),
            format!("{base}/image-to-image"),
            base.to_owned(),
        ],
        None => vec![format!("{model}/edit"), format!("{model}/image-to-image")],
    }
}

async fn schema(w: &Wire<'_>, model: &str) -> Result<Value, ProviderError> {
    let mut v = w
        .get(&about(
            w,
            &format!("models?endpoint_id={model}&expand=openapi-3.0"),
        ))
        .await?;
    v.pointer_mut("/models/0/openapi")
        .map(Value::take)
        .filter(Value::is_object)
        .ok_or_else(|| ProviderError::new(ErrorKind::ModelNotFound, "fal has no such model"))
}

fn form(root: &Value) -> Option<Form<'_>> {
    let sent = root
        .get("paths")?
        .as_object()?
        .values()
        .find_map(|p| p.pointer("/post/requestBody/content/application~1json/schema"))?;
    let fields = match sent.get("$ref").and_then(Value::as_str) {
        Some(r) => root.pointer(r.trim_start_matches('#'))?,
        None => sent,
    };
    Some(Form { root, fields })
}

pub(super) async fn create(w: &Wire<'_>, req: &CreateRequest) -> Result<Started, ProviderError> {
    let unknown = || ProviderError::new(ErrorKind::Protocol, "fal does not say what this model takes");
    let mut model = req.model.clone();
    let mut root = schema(w, &model).await?;
    if !req.wish.pictures().is_empty() {
        let video = matches!(req.wish, Wish::Video { .. });
        let sees = |root: &Value| form(root).is_some_and(|f| f.sees(video));
        if !sees(&root) {
            for other in with_pictures(&model, video) {
                match schema(w, &other).await {
                    Ok(r) if sees(&r) => {
                        (model, root) = (other, r);
                        break;
                    }
                    Ok(_) => {}
                    Err(e) if e.kind == ErrorKind::ModelNotFound => {}
                    Err(e) => return Err(e),
                }
            }
        }
    }
    let filled = form(&root).ok_or_else(unknown)?.fill(&req.wish, data_url)?;
    let body = Value::Object(filled.body);
    // What it will cost: the bill itself is only shown to a key with more rights.
    let price = json!({ "items": [{ "endpoint_id": model, "input": priced(&body) }] });
    let price = w.post(&about(w, "models/pricing/estimate"), &price).await.ok();
    let usd = usd_micros(price.as_ref().and_then(|v| v.get("cost_total")));
    let mut wire = w.again();
    wire.headers.insert(
        "X-Fal-Object-Lifecycle-Preference",
        HeaderValue::from_static(KEPT),
    );
    tasks(&req.model, req.wish.count().div_ceil(filled.makes), || async {
        let v = wire.post(&model, &body).await?;
        let at = |k: &str| v.get(k).and_then(Value::as_str);
        let (Some(id), Some(status), Some(response)) =
            (at("request_id"), at("status_url"), at("response_url"))
        else {
            return Err(ProviderError::new(ErrorKind::Protocol, "no task in the answer"));
        };
        Ok(Task {
            model: req.model.clone(),
            id: id.into(),
            more: json!({ "status": status, "response": response, "usd_micros": usd }),
        })
    })
    .await
}

/// The same input without the pictures themselves: they do not change the price.
fn priced(body: &Value) -> Value {
    let mut out = body.clone();
    if let Some(o) = out.as_object_mut() {
        o.retain(|_, v| !v.to_string().contains(";base64,"));
    }
    out
}

pub(super) async fn follow(w: &Wire<'_>, task: &Task) -> Result<Progress, ProviderError> {
    let at = |k: &str| {
        text_at(&task.more, k).ok_or_else(|| ProviderError::new(ErrorKind::Protocol, "unknown task"))
    };
    let v = w.get_given(at("/status")?).await?;
    match v.get("status").and_then(Value::as_str) {
        Some("IN_QUEUE" | "IN_PROGRESS") => Ok(Progress::Working(None)),
        Some("COMPLETED") if v.get("error").is_none_or(Value::is_null) => {
            let made = w.get_given(at("/response")?).await?;
            let mut made = files(found_in(&made), None)?;
            made.usd_micros = task.more.get("usd_micros").and_then(Value::as_i64);
            Ok(Progress::Done(made))
        }
        _ => Err(nothing(v.get("error").and_then(Value::as_str))),
    }
}

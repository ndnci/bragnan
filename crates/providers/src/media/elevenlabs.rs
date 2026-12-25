//! ElevenLabs: voices, sound effects, music, and the images and videos of others.
//! Docs: elevenlabs.io/docs/api-reference, api.elevenlabs.io/openapi.json.

use serde_json::{Value, json};

use super::fit::Shown;
use super::{
    Created, Creation, Progress, Started, Task, Wire, Wish, files, nothing, shelf, started_task, tasks,
    text_at,
};
use crate::{CreateRequest, ErrorKind, ModelInfo, ModelUse, ProviderError, Voice};

const FORMAT: &str = "output_format=mp3_44100_128";

/// A key may be limited to some of the service: refused here for that, it is still a good key.
pub(super) async fn check_key(w: &Wire<'_>) -> Result<(), ProviderError> {
    match w.get("v1/user/subscription").await {
        Err(e) if e.kind == ErrorKind::Auth && e.message.contains("missing_permissions") => Ok(()),
        other => other.map(drop),
    }
}

pub(super) async fn models(w: &Wire<'_>) -> Result<Vec<ModelInfo>, ProviderError> {
    let mut all = shelf::models(w.kind);
    // A key without the right to list voices still makes the rest.
    let Ok(v) = w.get("v1/models").await else {
        return Ok(all);
    };
    let speaks = |m: &&Value| m.get("can_do_text_to_speech").and_then(Value::as_bool) == Some(true);
    for m in v.as_array().into_iter().flatten().filter(speaks) {
        if let Some(id) = text_at(m, "/model_id") {
            all.push(ModelInfo {
                id: id.to_owned(),
                display_name: text_at(m, "/name").map(str::to_owned),
                context_window: None,
                uses: vec![ModelUse::Speech],
                sees: None,
                ..ModelInfo::default()
            });
        }
    }
    Ok(all)
}

/// The voices of the account: ElevenLabs' own and those the person added or made.
pub(super) async fn voices(w: &Wire<'_>) -> Result<Vec<Voice>, ProviderError> {
    let mut all = Vec::new();
    let mut page = String::new();
    // 100 a page; nobody picks among more than a thousand.
    for _ in 0..10 {
        let v = w
            .get(&format!(
                "v2/voices?page_size=100&sort=name&sort_direction=asc{page}"
            ))
            .await?;
        for voice in v.get("voices").and_then(Value::as_array).into_iter().flatten() {
            let Some(id) = text_at(voice, "/voice_id") else {
                continue;
            };
            let about: Vec<&str> = [
                "/labels/gender",
                "/labels/accent",
                "/labels/language",
                "/description",
            ]
            .iter()
            .filter_map(|p| text_at(voice, p))
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .collect();
            all.push(Voice {
                id: id.to_owned(),
                name: text_at(voice, "/name").unwrap_or(id).to_owned(),
                description: (!about.is_empty()).then(|| about.join(" · ").chars().take(200).collect()),
            });
        }
        match text_at(&v, "/next_page_token").filter(|t| {
            v.get("has_more").and_then(Value::as_bool) == Some(true)
                && t.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_=.".contains(&b))
        }) {
            Some(t) => page = format!("&next_page_token={t}"),
            None => break,
        }
    }
    Ok(all)
}

pub(super) async fn create(w: &Wire<'_>, req: &CreateRequest) -> Result<Started, ProviderError> {
    if let Wish::Speech { text, voice } = &req.wish {
        let file = speak(w, &req.model, text, voice.as_deref()).await?;
        return Ok(Started::Done(Created::of(vec![file])));
    }
    let way = shelf::way(w.kind, &req.model, !req.wish.pictures().is_empty())?;
    let mut filled = way.form().fill(&req.wish, |p| Shown {
        text: p.data_url(),
        object: json!({ "type": "inline_base64", "content_base64": p.base64(), "mime_type": p.mime }),
    })?;
    filled.body.insert("model_id".into(), json!(req.model));
    let body = Value::Object(filled.body);
    if matches!(req.wish, Wish::Music { .. } | Wish::Sound { .. }) {
        let file = w.post_for_file(&format!("{}?{FORMAT}", way.path), &body).await?;
        return Ok(Started::Done(Created::of(vec![file])));
    }
    tasks(&req.model, req.wish.count().div_ceil(filled.makes), || async {
        let mut task = started_task(req, &w.post(&way.path, &body).await?, "/id")?;
        task.more = json!({ "path": way.path });
        Ok(task)
    })
    .await
}

async fn speak(
    w: &Wire<'_>,
    model: &str,
    text: &str,
    voice: Option<&str>,
) -> Result<Creation, ProviderError> {
    let voice = match voice {
        // A voice is named by its id, which goes into the path.
        Some(v) if v.bytes().all(|b| b.is_ascii_alphanumeric()) && !v.is_empty() => v.to_owned(),
        Some(_) => {
            return Err(ProviderError::new(
                ErrorKind::BadRequest,
                "ElevenLabs names a voice by its id (letters and digits)",
            ));
        }
        None => {
            let v = w.get("v2/voices?page_size=1").await?;
            text_at(&v, "/voices/0/voice_id")
                .ok_or_else(|| ProviderError::new(ErrorKind::BadRequest, "no voice in this account"))?
                .to_owned()
        }
    };
    let body = json!({ "text": text, "model_id": model });
    w.post_for_file(&format!("v1/text-to-speech/{voice}?{FORMAT}"), &body)
        .await
}

pub(super) async fn follow(w: &Wire<'_>, task: &Task) -> Result<Progress, ProviderError> {
    let path = match text_at(&task.more, "/path") {
        Some(p @ ("v1/flows/image" | "v1/flows/video")) => p,
        _ => return Err(ProviderError::new(ErrorKind::Protocol, "unknown task")),
    };
    let v = w.get(&format!("{path}/{}", task.id)).await?;
    match v.get("status").and_then(Value::as_str) {
        Some("pending" | "generating") => Ok(Progress::Working(None)),
        Some("completed") => {
            let made = text_at(&v, "/content_url").map(Creation::url);
            files(made.into_iter().collect(), None).map(Progress::Done)
        }
        _ => Err(nothing(
            text_at(&v, "/error_message").or_else(|| text_at(&v, "/failure_reason")),
        )),
    }
}

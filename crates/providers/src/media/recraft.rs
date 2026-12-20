//! Recraft: images for design.
//! Docs: recraft.ai/docs/api-reference.

use serde_json::{Value, json};

use super::{Started, Wire, files, fit, openai, shelf};
use crate::{CreateRequest, ErrorKind, ProviderError};

/// A thousand units are one US dollar.
const UNIT: f64 = 1_000.0;
/// How far a changed picture goes from the one given, from 0 (the same) to 1 (another).
const STRENGTH: f64 = 0.5;

pub(super) async fn check_key(w: &Wire<'_>) -> Result<(), ProviderError> {
    w.get("users/me").await.map(drop)
}

pub(super) async fn create(w: &Wire<'_>, req: &CreateRequest) -> Result<Started, ProviderError> {
    let pictured = !req.wish.pictures().is_empty();
    let way = shelf::way(w.kind, &req.model, pictured)?;
    let mut body = way.form().fill(&req.wish, fit::data_url)?.body;
    body.insert("model".into(), json!(req.model));
    if pictured {
        body.insert("strength".into(), json!(STRENGTH));
    }
    let v = w.post(&way.path, &Value::Object(body)).await.map_err(|e| {
        // An empty balance is said as a wrong request.
        if e.message.contains("not_enough_credits") {
            ProviderError {
                kind: ErrorKind::Quota,
                ..e
            }
        } else {
            e
        }
    })?;
    let mut made = files(openai::images(&v)?, None)?;
    let units = v.get("credits").and_then(Value::as_f64);
    made.usd_micros = units.map(|c| (c * UNIT).ceil() as i64);
    Ok(Started::Done(made))
}

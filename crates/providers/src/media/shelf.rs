//! The models of the services that publish no list of them, with what each one takes: written by
//! `scripts/media-models.py` from their official API descriptions.

use std::sync::LazyLock;

use serde::Deserialize;
use serde_json::Value;

use super::fit::Form;
use crate::{ErrorKind, ModelInfo, ModelUse, ProviderError, ProviderKind};

#[derive(Deserialize)]
pub(super) struct Way {
    pub path: String,
    pub fields: Value,
}

#[derive(Deserialize)]
pub(super) struct Entry {
    service: ProviderKind,
    pub model: String,
    uses: Vec<ModelUse>,
    #[serde(flatten)]
    words: Way,
    /// Where and how the model starts from a picture, when it is not the same request.
    from: Option<Way>,
}

static SHELF: LazyLock<Vec<Entry>> =
    LazyLock::new(|| serde_json::from_str(include_str!("models.json")).unwrap_or_default());

pub(crate) fn models(kind: ProviderKind) -> Vec<ModelInfo> {
    SHELF
        .iter()
        .filter(|e| e.service == kind)
        .map(|e| ModelInfo {
            id: e.model.clone(),
            display_name: None,
            context_window: None,
            uses: e.uses.clone(),
            sees: None,
            ..ModelInfo::default()
        })
        .collect()
}

impl Way {
    pub(super) fn form(&self) -> Form<'_> {
        Form::plain(&self.fields)
    }
}

/// How a model is asked, with a picture or without.
pub(super) fn way(
    kind: ProviderKind,
    model: &str,
    with_picture: bool,
) -> Result<&'static Way, ProviderError> {
    let entry = SHELF
        .iter()
        .find(|e| e.service == kind && e.model == model)
        .ok_or_else(|| ProviderError::new(ErrorKind::ModelNotFound, "this service has no such model"))?;
    Ok(match &entry.from {
        Some(from) if with_picture => from,
        _ => &entry.words,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::{Shape, Wish, fit, makes};

    #[test]
    fn every_model_takes_an_ordinary_request() {
        assert!(SHELF.len() > 100, "{}", SHELF.len());
        for e in SHELF.iter() {
            assert!(super::super::valid_model(&e.model), "{}", e.model);
            for u in &e.uses {
                assert!(makes(e.service).contains(u), "{} {u:?}", e.model);
                let prompt = "a red boat".to_owned();
                let wish = match u {
                    ModelUse::Image => Wish::Image {
                        prompt,
                        count: 1,
                        shape: Some(Shape::Wide),
                        from: vec![],
                        transparent: false,
                    },
                    ModelUse::Video => Wish::Video {
                        prompt,
                        seconds: Some(6),
                        shape: Some(Shape::Tall),
                        from: None,
                    },
                    ModelUse::Music => Wish::Music {
                        prompt,
                        lyrics: None,
                        seconds: Some(30),
                        instrumental: true,
                    },
                    _ => Wish::Sound {
                        prompt,
                        seconds: Some(3),
                    },
                };
                let filled = e.words.form().fill(&wish, fit::data_url);
                // A model that only changes pictures says so.
                if let Err(err) = filled {
                    assert!(err.message.contains("picture"), "{}: {err}", e.model);
                }
            }
        }
    }
}

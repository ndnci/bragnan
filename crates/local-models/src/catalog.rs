//! The models that can be installed: the index of the LocalAI version the install uses, with the
//! size of each (`scripts/local-models.py` writes it).

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::machine::Needs;

const MB: u64 = 1024 * 1024;

/// What a model is for. `code` and `vision` say more of a model that answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = LocalModelUse)]
pub enum Use {
    Chat,
    Code,
    Vision,
    Embedding,
    Transcription,
    Speech,
    Image,
    Video,
    Music,
    Sound,
}

impl Use {
    pub const ALL: [Self; 10] = [
        Self::Chat,
        Self::Code,
        Self::Vision,
        Self::Embedding,
        Self::Transcription,
        Self::Speech,
        Self::Image,
        Self::Video,
        Self::Music,
        Self::Sound,
    ];
}

#[derive(Debug, Clone, Deserialize)]
pub struct CatalogModel {
    /// Its name in the index, which is also its name once installed.
    pub id: String,
    pub uses: Vec<Use>,
    /// Bytes to download.
    pub size: u64,
    /// How large the model is, as its publisher says it (`8B`).
    pub params: Option<String>,
    /// How its numbers are rounded to take less room (`Q4_K_M`).
    pub quant: Option<String>,
    pub license: Option<String>,
    #[serde(default)]
    pub noncommercial: bool,
    /// Published without the training that makes it refuse harmful requests.
    #[serde(default)]
    pub unfiltered: bool,
    /// Its engine only works with a graphics card.
    #[serde(default)]
    pub gpu: bool,
    /// Its engine comes with Python and its libraries: gigabytes more to download.
    #[serde(default)]
    pub heavy: bool,
    pub page: Option<String>,
    /// One sentence of its publisher, in English.
    pub about: Option<String>,
}

impl CatalogModel {
    pub fn is_for(&self, u: Use) -> bool {
        self.uses.contains(&u)
    }

    pub fn needs(&self) -> Needs {
        Needs::of(&self.uses, self.size, self.gpu, self.heavy)
    }

    /// The words a search looks in.
    fn matches(&self, words: &[String]) -> bool {
        let text = [
            Some(&self.id),
            self.params.as_ref(),
            self.quant.as_ref(),
            self.license.as_ref(),
            self.about.as_ref(),
        ]
        .into_iter()
        .flatten()
        .map(|t| t.to_lowercase())
        .collect::<Vec<_>>()
        .join(" ");
        words.iter().all(|w| text.contains(w))
    }
}

#[derive(Deserialize)]
struct Doc {
    localai: String,
    models: Vec<CatalogModel>,
}

fn doc() -> &'static Doc {
    static DOC: OnceLock<Doc> = OnceLock::new();
    DOC.get_or_init(|| {
        serde_json::from_str(include_str!("../catalog.json")).unwrap_or(Doc {
            localai: String::new(),
            models: Vec::new(),
        })
    })
}

/// Every model that can be installed, by name.
pub fn catalog() -> &'static [CatalogModel] {
    &doc().models
}

/// The LocalAI version the catalog was made from.
pub fn localai_version() -> &'static str {
    &doc().localai
}

pub fn model(id: &str) -> Option<&'static CatalogModel> {
    catalog().iter().find(|m| m.id == id)
}

/// The models for a use that hold every word of `query`.
pub fn search(wanted: Option<Use>, query: &str) -> impl Iterator<Item = &'static CatalogModel> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    catalog()
        .iter()
        .filter(move |m| wanted.is_none_or(|u| m.is_for(u)) && m.matches(&words))
}

impl Needs {
    /// An estimate, from what weighs the most: the weights are read whole into memory, and the
    /// work around them takes room of its own.
    pub fn of(uses: &[Use], size: u64, gpu: bool, heavy: bool) -> Self {
        let creates = uses
            .iter()
            .any(|u| matches!(u, Use::Image | Use::Video | Use::Music | Use::Sound));
        let weights = size / MB;
        let memory_mb = if creates {
            // The picture or the film being made sits beside the weights.
            weights + weights / 4 + 1024
        } else if uses.contains(&Use::Chat) {
            // The conversation being read.
            weights + weights / 8 + 768
        } else {
            weights + weights / 4 + 256
        };
        Self {
            memory_mb,
            disk_mb: weights + if heavy { 8 * 1024 } else { 1024 },
            gpu,
            slow_without_gpu: creates || weights > 8 * 1024,
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn the_catalog_is_the_one_of_the_localai_that_gets_installed() {
        assert_eq!(localai_version(), include_str!("../localai.txt").trim());
        assert!(catalog().len() > 1500, "only {} models", catalog().len());
        for u in Use::ALL {
            let n = catalog().iter().filter(|m| m.is_for(u)).count();
            assert!(n > 0, "no model for {u:?}");
        }
    }

    #[test]
    fn every_entry_can_be_installed_and_shown() {
        let mut seen = HashSet::new();
        for m in catalog() {
            assert!(seen.insert(&m.id), "{} is there twice", m.id);
            assert!(crate::client::valid_name(&m.id), "{}", m.id);
            assert!(!m.uses.is_empty() && m.size > 0, "{}", m.id);
            assert!(
                m.page.as_deref().is_none_or(|p| p.starts_with("https://")),
                "{}",
                m.id
            );
        }
    }

    #[test]
    fn a_search_wants_every_word() {
        let all: Vec<_> = search(None, "").collect();
        assert_eq!(all.len(), catalog().len());
        let found: Vec<_> = search(Some(Use::Chat), "QWEN3 8b").collect();
        assert!(!found.is_empty());
        assert!(found.iter().all(|m| m.is_for(Use::Chat)));
        assert_eq!(search(None, "no such model anywhere").count(), 0);
    }
}

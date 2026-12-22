//! What the installer was told to add to a new instance, asked for once when the first account is made,
//! from the terminal or from the browser: the science kits (ADR-0100) and the model of memory search
//! (ADR-0062). The worker downloads them in the background.

use bragnan_core::config::Config;
use bragnan_core::error::Error;
use bragnan_db::Db;
use bragnan_memory::local_models::{DEFAULT_MODEL, Store};
use uuid::Uuid;

use crate::{embedding_models, kits};

/// Something that could not be asked for. The account exists all the same, and both can be added in
/// Administration.
#[derive(Debug)]
pub enum Missed {
    Kit(String, Error),
    MemorySearch(Error),
}

impl std::fmt::Display for Missed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Kit(kit, e) => write!(
                f,
                "The science kit {kit} is not installed ({}): add kits in Administration, Kits.",
                e.message
            ),
            Self::MemorySearch(e) => write!(
                f,
                "The model of memory search is not installed ({}): install it in Administration, Memory search.",
                e.message
            ),
        }
    }
}

/// Asks for all of it, as the owner who was just created.
pub async fn ask(cfg: &Config, db: &Db, store: &Store, owner: Uuid) -> Vec<Missed> {
    let mut missed = Vec::new();
    for kit in &cfg.install_kits {
        if let Err(e) = kits::want(db, kit, owner).await {
            missed.push(Missed::Kit(kit.clone(), e));
        }
    }
    if cfg.install_memory_search
        && let Err(e) = embedding_models::request(db, store, DEFAULT_MODEL).await
    {
        missed.push(Missed::MemorySearch(e));
    }
    missed
}

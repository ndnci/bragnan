//! What the installer was told to add to a new instance, asked for once when the first account is made,
//! from the terminal or from the browser: the science kits (ADR-0100), the model of memory search
//! (ADR-0062), which browser the assistant has (ADR-0153), how the home screen is arranged (ADR-0156) and which
//! features are on or off (ADR-0157). The worker downloads what has to be, in the background.

use bragnan_core::config::Config;
use bragnan_core::error::Error;
use bragnan_core::features::{self, Switch};
use bragnan_db::{Db, Scope, db_err};
use bragnan_memory::local_models::{DEFAULT_MODEL, Store};
use bragnan_vault::Envelope;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{embedding_models, kits, sandbox_features};

/// Something that could not be asked for. The account exists all the same, and both can be added in
/// Administration.
#[derive(Debug)]
pub enum Missed {
    Kit(String, Error),
    MemorySearch(Error),
    Browser(Error),
    Layout(Error),
    Feature(String, Error),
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
            Self::Browser(e) => write!(
                f,
                "The browser you chose was not saved ({}): choose it in Administration, Instance.",
                e.message
            ),
            Self::Feature(id, e) => write!(
                f,
                "The feature {id} stays as an instance starts ({}): change it in Administration, Features.",
                e.message
            ),
            Self::Layout(e) => write!(
                f,
                "The arrangement of the home screen was not saved ({}): choose it in Administration, Instance.",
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

/// Saves the settings the installer was told, as the owner who was just created: which browser the assistant has
/// (its image is only downloaded once an administrator turns the browser on) and how the home screen is arranged.
pub async fn settings(cfg: &Config, db: &Db, envelope: &Envelope, owner: Scope) -> Vec<Missed> {
    let mut missed = Vec::new();
    let browser = cfg
        .install_browser
        .as_deref()
        .filter(|b| *b != bragnan_core::browser_engines::AUTO);
    if let Some(engine) = browser
        && let Err(e) = start_from(db, envelope, owner, "browser_engine", "engine", engine).await
    {
        missed.push(Missed::Browser(e));
    }
    let helpers = cfg
        .install_helpers_browser
        .as_deref()
        .filter(|b| *b != bragnan_core::browser_engines::HELPERS);
    if let Some(engine) = helpers
        && let Err(e) = start_from(db, envelope, owner, "helpers_browser", "engine", engine).await
    {
        missed.push(Missed::Browser(e));
    }
    let layout = cfg.install_layout.filter(|l| *l != bragnan_core::layouts::FIRST);
    if let Some(id) = layout
        && let Err(e) = start_from(db, envelope, owner, "home_layout", "value", id).await
    {
        missed.push(Missed::Layout(e));
    }
    let mut sandbox = Vec::new();
    for (id, on) in &cfg.install_features {
        let Some(f) = features::get(id) else { continue };
        if f.switch == Switch::Sandbox {
            sandbox.push((id.as_str(), *on));
            continue;
        }
        if let Some(setting) = f.setting()
            && let Err(e) = start_from(
                db,
                envelope,
                owner,
                &setting,
                "value",
                if *on { "on" } else { "off" },
            )
            .await
        {
            missed.push(Missed::Feature(id.clone(), e));
        }
    }
    if cfg.sandbox.is_some()
        && !sandbox.is_empty()
        && let Err(e) = in_sandbox(cfg, db, owner, &sandbox).await
    {
        missed.push(Missed::Feature(
            sandbox.iter().map(|(id, _)| *id).collect::<Vec<_>>().join(", "),
            e,
        ));
    }
    missed
}

/// The switches of the code sandbox are moved together: what they download is asked for by the worker, which looks
/// at them when it starts and every hour.
async fn in_sandbox(cfg: &Config, db: &Db, owner: Scope, told: &[(&str, bool)]) -> Result<(), Error> {
    let start = sandbox_features::read(db, owner, sandbox_features::Features::from_config(cfg)).await?;
    let wanted = told.iter().fold(start, |now, (id, on)| now.turned(id, *on));
    let mut tx = db.scoped(owner).await?;
    sandbox_features::set(&mut tx, owner, wanted).await?;
    tx.commit().await.map_err(db_err)
}

async fn start_from(
    db: &Db,
    envelope: &Envelope,
    owner: Scope,
    setting: &str,
    field: &'static str,
    value: &str,
) -> Result<(), Error> {
    let Some(unit) = bragnan_settings::catalog::unit(setting) else {
        return Ok(());
    };
    let values = bragnan_settings::Values::from([(field, Zeroizing::new(value.to_owned()))]);
    let mut tx = db.scoped(owner).await?;
    bragnan_settings::save(&mut tx, envelope, owner, unit, &values).await?;
    tx.commit().await.map_err(db_err)
}

#[cfg(test)]
mod tests {
    use bragnan_core::browser_engines::{AUTO, CHOICES, FOR_HELPERS, HELPERS, OWN, all};
    use bragnan_core::features::{self, Switch};

    #[test]
    fn the_installer_offers_every_feature_that_has_a_switch() {
        let script = include_str!("../../../deploy/install/install.sh");
        let expected: Vec<String> = features::all()
            .iter()
            .filter(|f| f.switch != Switch::Elsewhere)
            .map(|f| {
                let on = match f.switch {
                    // As the catalog of settings starts them.
                    Switch::Setting => matches!(f.id.as_str(), "wake_phrase" | "thinking"),
                    _ => f.default,
                };
                let marks: Vec<&str> = [(f.sensitive, "sensitive"), (f.experimental, "experimental")]
                    .into_iter()
                    .filter_map(|(has, mark)| has.then_some(mark))
                    .collect();
                let needs = if f.switch == Switch::Sandbox {
                    "sandbox"
                } else {
                    ""
                };
                let on = if on { "on" } else { "off" };
                [&f.id, on, needs, &marks.join(", "), &f.name, &f.about].join("|")
            })
            .collect();
        let list = format!("FEATURES=\"{}\"\n", expected.join("\n"));
        assert!(script.contains(&list), "the installer should have:\n{list}");
    }

    #[test]
    fn the_installer_offers_every_browser_in_order() {
        let script = include_str!("../../../deploy/install/install.sh");
        let line = script
            .lines()
            .find_map(|l| l.strip_prefix("BROWSERS=\""))
            .and_then(|l| l.strip_suffix('"'))
            .unwrap_or_else(|| panic!("no BROWSERS= line in the installer"));
        // One's own needs an address, which is given in the app.
        let offered: Vec<_> = CHOICES.iter().filter(|c| **c != OWN).copied().collect();
        assert_eq!(line.split(' ').collect::<Vec<_>>(), offered);
        assert_eq!(CHOICES[0], AUTO);
        // What it says of each, and the memory from which it recommends the complete one.
        for e in all().iter().filter(|e| !e.remote) {
            assert!(script.contains(&format!("    {})", e.id)), "{}", e.id);
        }
        let from = all()
            .iter()
            .filter_map(|e| e.recommended_from_mb)
            .max()
            .unwrap_or_default();
        assert!(script.contains(&format!("BROWSER_FULL_FROM_MB={from}\n")));
        // Those of helpers, the recommended one first.
        assert!(script.contains(&format!("HELPERS_BROWSERS=\"{}\"\n", FOR_HELPERS.join(" "))));
        assert_eq!(FOR_HELPERS[0], HELPERS);
    }
}

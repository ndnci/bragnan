//! The skills that come with Bragnan (ADR-0088): written in `skills/`, part of the binary, and
//! installed for everyone. Each person then owns theirs:
//!
//! - one they did not change follows the updates of Bragnan;
//! - one they changed is never overwritten, the new version is offered;
//! - one they deleted or turned off stays so;
//! - one that Bragnan no longer ships stays too, and says so.
//!
//! Nothing runs in the background: [`sync`] is called where the person's skills are about to be
//! read, and does nothing while they are up to date with the running version.

use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

use bragnan_core::error::Error;
use bragnan_core::ids::new_id;
use bragnan_db::{Db, Scope, Tx, db_err, sqlx};
use serde_json::Value;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::skill_files::{self, SkillFile};
use crate::skills::{self, Draft, Skill};

include!(concat!(env!("OUT_DIR"), "/shipped_skills.rs"));

/// A skill as this version of Bragnan ships it.
#[derive(Debug, Clone)]
pub struct Shipped {
    pub draft: Draft,
    /// author, category, license, version.
    pub origin: Value,
    pub files: Vec<SkillFile>,
    /// SHA-256 of its content.
    pub checksum: String,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn checksum(d: &Draft, files: &[SkillFile]) -> String {
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|f| (f.path.as_str(), f.content.as_str()))
        .collect();
    let content = serde_json::json!([d.name, d.description, d.instructions, d.tools, files]);
    hex(&Sha256::digest(content.to_string().as_bytes()))
}

fn read(files: &[(&str, &str)]) -> Result<BTreeMap<String, Shipped>, Error> {
    let mut folders: BTreeMap<&str, BTreeMap<String, Vec<u8>>> = BTreeMap::new();
    for (path, content) in files {
        if let Some((folder, rest)) = path.split_once('/') {
            folders
                .entry(folder)
                .or_default()
                .insert(rest.to_owned(), content.as_bytes().to_vec());
        }
    }
    let mut out = BTreeMap::new();
    for (folder, entries) in folders {
        let f = skill_files::from_entries(entries)?;
        if f.parsed.draft.name != folder || !f.skipped.is_empty() {
            return Err(Error::field("name", "invalid"));
        }
        out.insert(
            folder.to_owned(),
            Shipped {
                checksum: checksum(&f.parsed.draft, &f.files),
                draft: f.parsed.draft,
                origin: f.parsed.origin,
                files: f.files,
            },
        );
    }
    Ok(out)
}

static ALL: LazyLock<BTreeMap<String, Shipped>> = LazyLock::new(|| {
    read(FILES).unwrap_or_else(|e| {
        // A test reads them all: this cannot happen in a build that passed.
        tracing::error!(error = %e.message, "the shipped skills could not be read");
        BTreeMap::new()
    })
});

static BUNDLE: LazyLock<String> = LazyLock::new(|| {
    let all: Vec<&str> = ALL.values().map(|s| s.checksum.as_str()).collect();
    hex(&Sha256::digest(all.join("\n").as_bytes()))
});

/// Every skill this version ships, by name.
pub fn all() -> &'static BTreeMap<String, Shipped> {
    &ALL
}

/// What a person received of a shipped skill.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct State {
    /// They changed it.
    pub edited: bool,
    /// They changed it, and this version of Bragnan has a newer one.
    pub update: bool,
    /// This version of Bragnan no longer ships it.
    pub retired: bool,
}

/// Where each shipped skill of the person stands, by skill id.
pub async fn states(tx: &mut Tx) -> Result<HashMap<Uuid, (String, State)>, Error> {
    let rows: Vec<(String, Uuid, String, bool)> = sqlx::query_as(
        "SELECT name, skill_id, checksum, edited FROM skill_shipped WHERE skill_id IS NOT NULL",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(rows
        .into_iter()
        .map(|(name, id, checksum, edited)| {
            let now = ALL.get(&name);
            let state = State {
                edited,
                update: edited && now.is_some_and(|s| s.checksum != checksum),
                retired: now.is_none(),
            };
            (id, (name, state))
        })
        .collect())
}

/// The shipped skills the person does not have: deleted, or never installed because a skill of
/// theirs had the name.
pub async fn missing(tx: &mut Tx) -> Result<Vec<&'static Shipped>, Error> {
    let gone: Vec<String> =
        sqlx::query_scalar("SELECT name FROM skill_shipped WHERE skill_id IS NULL ORDER BY name")
            .fetch_all(&mut **tx)
            .await
            .map_err(db_err)?;
    Ok(gone.iter().filter_map(|n| ALL.get(n)).collect())
}

/// Brings the person's shipped skills up to date with the running version.
pub async fn sync(db: &Db, scope: Scope) -> Result<(), Error> {
    // The skills of a kit come with the kit (ADR-0100).
    let kits: Vec<String> = crate::kits::installed(db)
        .await?
        .into_iter()
        .map(|(k, _)| k.id.clone())
        .collect();
    let bundle = format!("{}:{}", *BUNDLE, kits.join(","));
    let mut tx = db.scoped(scope).await?;
    if up_to_date(&mut tx, &bundle).await? {
        return tx.commit().await.map_err(db_err);
    }
    // One at a time per person: a message and the Skills screen may both ask.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('bragnan.skills.' || app_user()::text, 0))")
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    if up_to_date(&mut tx, &bundle).await? {
        return tx.commit().await.map_err(db_err);
    }
    let rows: Vec<(String, Option<Uuid>, String, bool)> =
        sqlx::query_as("SELECT name, skill_id, checksum, edited FROM skill_shipped")
            .fetch_all(&mut *tx)
            .await
            .map_err(db_err)?;
    let known: HashMap<String, (Option<Uuid>, String, bool)> = rows
        .into_iter()
        .map(|(name, id, checksum, edited)| (name, (id, checksum, edited)))
        .collect();
    for (name, s) in ALL.iter() {
        let kit = s.origin["kit"].as_str();
        let without_kit = kit.is_some_and(|k| !kits.iter().any(|i| i == k));
        match known.get(name) {
            None if without_kit => {}
            // Its kit was uninstalled: the skill goes with it, and comes back with the kit, unless
            // the person changed it, which makes it theirs.
            Some((Some(id), _, false)) if without_kit => {
                crate::skills::delete(&mut tx, *id).await?;
                sqlx::query("DELETE FROM skill_shipped WHERE name = $1")
                    .bind(name)
                    .execute(&mut *tx)
                    .await
                    .map_err(db_err)?;
            }
            None => {
                let id = insert(&mut tx, scope, s).await?;
                record(&mut tx, scope, name, id, &s.checksum).await?;
            }
            Some((Some(id), checksum, false)) if *checksum != s.checksum => {
                write(&mut tx, scope, *id, s).await?;
                record(&mut tx, scope, name, Some(*id), &s.checksum).await?;
            }
            // Up to date, changed by the person, or deleted.
            Some(_) => {}
        }
    }
    sqlx::query(
        "INSERT INTO skill_sync (tenant_id, user_id, bundle) VALUES ($1, $2, $3)
         ON CONFLICT (tenant_id, user_id) DO UPDATE SET bundle = excluded.bundle, synced_at = now()",
    )
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(&bundle)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)
}

async fn up_to_date(tx: &mut Tx, bundle: &str) -> Result<bool, Error> {
    let at: Option<String> = sqlx::query_scalar("SELECT bundle FROM skill_sync")
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(at.as_deref() == Some(bundle))
}

/// Puts a shipped skill back as Bragnan ships it: after a deletion, or over the person's changes.
pub async fn restore(tx: &mut Tx, scope: Scope, name: &str) -> Result<Skill, Error> {
    let s = ALL.get(name).ok_or_else(Error::not_found)?;
    let had: Option<Uuid> =
        sqlx::query_scalar::<_, Option<Uuid>>("SELECT skill_id FROM skill_shipped WHERE name = $1")
            .bind(name)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?
            .flatten();
    let id = match had {
        Some(id) => {
            write(tx, scope, id, s).await?;
            id
        }
        None => insert(tx, scope, s)
            .await?
            .ok_or_else(|| Error::field("name", "taken"))?,
    };
    record(tx, scope, name, Some(id), &s.checksum).await?;
    skills::get(tx, id).await
}

/// The person changed this skill: updates of Bragnan no longer overwrite it.
pub(crate) async fn edited(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    sqlx::query("UPDATE skill_shipped SET edited = true, updated_at = now() WHERE skill_id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// Adds the skill, active; nothing when the person already has one with this name.
async fn insert(tx: &mut Tx, scope: Scope, s: &Shipped) -> Result<Option<Uuid>, Error> {
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO skills (id, tenant_id, user_id, name, description, instructions, tools, source, origin, status,
                             reviewed_at, changed_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, 'bragnan', $8, 'active', now(), 'bragnan')
         ON CONFLICT (tenant_id, user_id, name) DO NOTHING RETURNING id",
    )
    .bind(new_id())
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(&s.draft.name)
    .bind(&s.draft.description)
    .bind(&s.draft.instructions)
    .bind(&s.draft.tools)
    .bind(&s.origin)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    if let Some(id) = id
        && !s.files.is_empty()
    {
        skill_files::set(tx, scope, id, &s.files).await?;
    }
    Ok(id)
}

/// Replaces the content, keeping whether the skill is on and the name the person gave it.
async fn write(tx: &mut Tx, scope: Scope, id: Uuid, s: &Shipped) -> Result<(), Error> {
    sqlx::query(
        "UPDATE skills SET description = $2, instructions = $3, tools = $4, origin = $5, version = version + 1,
                updated_at = now(), changed_by = 'bragnan', change_reason = NULL, change_run_id = NULL,
                restored_from = NULL
         WHERE id = $1",
    )
    .bind(id)
    .bind(&s.draft.description)
    .bind(&s.draft.instructions)
    .bind(&s.draft.tools)
    .bind(&s.origin)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    skill_files::set(tx, scope, id, &s.files).await
}

async fn record(
    tx: &mut Tx,
    scope: Scope,
    name: &str,
    id: Option<Uuid>,
    checksum: &str,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO skill_shipped (tenant_id, user_id, name, skill_id, checksum) VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (tenant_id, user_id, name)
         DO UPDATE SET skill_id = excluded.skill_id, checksum = excluded.checksum, edited = false,
                       updated_at = now()",
    )
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(name)
    .bind(id)
    .bind(checksum)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn every_shipped_skill_can_be_read_and_is_complete() {
        let all = read(FILES).unwrap();
        assert!(all.len() >= 40, "{}", all.len());
        for (name, s) in &all {
            let d = &s.draft;
            assert!(
                d.description.chars().count() <= 160,
                "{name}: too long for a list"
            );
            assert!(d.description.ends_with('.'), "{name}");
            let category = s.origin["category"].as_str().unwrap_or_default();
            assert!(
                bragnan_apps::manifest::CATEGORIES.contains(&category),
                "{name}: {category}"
            );
            for k in ["author", "license"] {
                assert!(s.origin[k].is_string(), "{name} has no {k}");
            }
            let version = s.origin["version"].as_str().unwrap_or_default();
            assert!(version.split('.').count() == 3, "{name}: version {version}");
        }
    }

    #[test]
    fn the_checksum_follows_the_content() {
        let s = ALL.values().next().unwrap();
        let mut d = s.draft.clone();
        assert_eq!(checksum(&d, &s.files), s.checksum);
        d.instructions.push('.');
        assert_ne!(checksum(&d, &s.files), s.checksum);
    }
}

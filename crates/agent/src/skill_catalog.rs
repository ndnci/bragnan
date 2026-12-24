//! Skills of the public catalog (ADR-0088): published from a person's own skill, read, installed
//! and updated. They travel in the same signed packages as apps (ADR-0065), with `kind: skill`.
//!
//! A skill grants nothing, so anyone may install one: it arrives **waiting for review**, as a file
//! they import does, and its scripts run only in the sandbox, each run asked. Publishing follows the
//! rules of apps: who may publish, how often (ADR-0077), and the catalog's own reviewers.

use std::collections::BTreeMap;

use bragnan_apps::manifest::{self, BRAGNAN_VERSION, HOST_API, Kind};
use bragnan_apps::market::{self, Publication, remote_error};
use bragnan_apps::package::{self, Package};
use bragnan_apps::remote::{AppPage, Catalog, InstanceSigner, RemoteError};
use bragnan_apps::{drafts, publish};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::reference;
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err, sqlx};
use bragnan_vault::Envelope;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::skill_files::{self, Folder, SkillFile};
use crate::skills::{self, Skill, Status};

/// What the person says about the skill they publish, besides its content.
#[derive(Debug, Clone, Default)]
pub struct Details {
    /// The name people read, such as "Weekly review".
    pub title: String,
    pub version: String,
    pub categories: Vec<String>,
    /// SPDX identifier.
    pub license: String,
    /// The name shown as the author.
    pub author: String,
    /// For the catalog's reviewers.
    pub notes: String,
}

/// The id a person's skill has in the catalog: their publisher key makes it theirs alone.
pub fn catalog_id(publisher_key: &str, name: &str) -> String {
    format!("skill.p{}.{name}", publish::fingerprint(publisher_key))
}

/// The package of a skill, unsigned files by path: its `SKILL.md`, its files, and a page that shows
/// the whole procedure, so that people read what they are about to install.
pub fn files(
    id: &str,
    skill: &Skill,
    files: &[SkillFile],
    d: &Details,
) -> Result<BTreeMap<String, Vec<u8>>, Error> {
    let mut published = skill.clone();
    published.origin = json!({
        "author": d.author.trim(), "license": d.license.trim(), "version": d.version.trim(),
        "category": d.categories.first(),
    });
    // The versions of Bragnan that install skills of the catalog.
    let range = semver_range();
    let manifest = json!({
        "schema": 2, "kind": "skill", "id": id, "version": d.version.trim(),
        "api": format!("^{}", HOST_API.major), "bragnan": range,
        "name": { "en": d.title.trim() }, "description": { "en": skill.description },
        "author": { "name": d.author.trim() }, "license": d.license.trim(), "categories": d.categories,
    });
    let mut readme = format!("{}\n\n{}\n", skill.description, skill.instructions);
    if !skill.tools.is_empty() {
        readme.push_str(&format!(
            "\n**Tools it uses**: {}\n",
            skill
                .tools
                .iter()
                .map(|t| format!("`{t}`"))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    if !files.is_empty() {
        readme.push_str("\n**Files**\n\n");
        for f in files {
            readme.push_str(&format!("- `{}`\n", f.path));
        }
    }
    let mut out: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    out.insert(
        "manifest.json".into(),
        serde_json::to_vec_pretty(&manifest).map_err(Error::internal)?,
    );
    out.insert(manifest::README.into(), readme.into_bytes());
    out.insert(manifest::SKILL.into(), skills::export(&published).into_bytes());
    for f in files {
        out.insert(f.path.clone(), f.content.clone().into_bytes());
    }
    Ok(out)
}

/// From the version that can install skills on; pre-releases count as their version.
fn semver_range() -> String {
    let v: Vec<&str> = BRAGNAN_VERSION.split(['.', '-']).take(2).collect();
    format!(">={}", v.join("."))
}

fn check(d: &Details) -> Result<(), Error> {
    let title = d.title.trim();
    if title.is_empty() || title.chars().count() > 60 {
        return Err(Error::field("title", "length"));
    }
    if d.author.trim().is_empty() || d.author.trim().len() > 100 {
        return Err(Error::field("author", "length"));
    }
    if d.categories.is_empty() {
        return Err(Error::field("category", "required"));
    }
    if reference::license_expression(&d.license).is_none() {
        return Err(Error::field("license", "invalid_license"));
    }
    Ok(())
}

/// Sends a skill to the catalog, signed with the person's publisher key. Callers ask every time.
pub async fn publish(
    db: &Db,
    env: &Envelope,
    scope: Scope,
    cat: Catalog<'_>,
    signer: &InstanceSigner<'_>,
    skill_id: Uuid,
    d: &Details,
) -> Result<Publication, Error> {
    check(d)?;
    let mut tx = db.scoped(scope).await?;
    let skill = skills::get(&mut tx, skill_id).await?;
    let own = skill_files::list(&mut tx, skill_id).await?;
    tx.commit().await.map_err(db_err)?;
    // Somebody else's work is not published under this person's name.
    if matches!(skill.source.as_str(), "bragnan" | "catalog") {
        return Err(Error::field("skill", "skill_not_yours"));
    }
    if skill.status == Status::Review {
        return Err(Error::field("skill", "skill_to_review"));
    }
    let texts: BTreeMap<String, String> = own
        .iter()
        .map(|f| (f.path.clone(), f.content.clone()))
        .chain([(manifest::SKILL.to_owned(), skills::export(&skill))])
        .collect();
    let leaks = drafts::secret_lines_in(&texts);
    if !leaks.is_empty() {
        let mut e = Error::field("skill", "secret");
        e.message = format!("These lines look like secrets: {}.", leaks.join(", "));
        return Err(e);
    }
    let (key, public) = drafts::publisher_key(db, env, scope).await?;
    let content = files(&catalog_id(&public, &skill.name), &skill, &own, d)?;
    let (bytes, pkg) = package::pack(content, Some(&key)).map_err(not_publishable)?;
    pkg.manifest.check_catalog().map_err(not_publishable)?;
    market::send(
        db,
        scope,
        cat,
        signer,
        &pkg,
        &bytes,
        &d.notes,
        market::From::Skill(skill_id),
    )
    .await
}

fn not_publishable(e: bragnan_apps::AppError) -> Error {
    let mut err = Error::field("skill", "skill_not_publishable");
    err.message = e.to_string();
    err
}

/// The version to propose for the next publication: one more than the last one sent.
pub fn next_version(sent: &[Publication], skill_id: Uuid) -> String {
    sent.iter()
        .filter(|p| p.skill_id == Some(skill_id))
        .filter_map(|p| parts(&p.version))
        .max()
        .map_or_else(|| "1.0.0".into(), |(a, b, _)| format!("{a}.{}.0", b + 1))
}

fn parts(v: &str) -> Option<(u64, u64, u64)> {
    let mut it = v.split(['.', '-', '+']).map(|p| p.parse::<u64>().ok());
    Some((it.next()??, it.next()??, it.next()??))
}

/// A skill's page in the catalog; an app has none here.
pub async fn page(cat: Catalog<'_>, id: &str) -> Result<AppPage, Error> {
    let page = cat.app(id).await.map_err(remote_error)?;
    if page.kind != Kind::Skill {
        return Err(remote_error(RemoteError::NotFound));
    }
    Ok(page)
}

fn folder(pkg: &Package) -> Result<Folder, Error> {
    skill_files::from_entries(
        pkg.files
            .iter()
            .filter(|(p, _)| *p == manifest::SKILL || package::skill_path(p))
            .map(|(p, d)| (p.clone(), d.clone()))
            .collect(),
    )
}

/// Installs the newest version this Bragnan can use, or brings the one the person has up to date.
/// Either way it waits for their review before it is used.
pub async fn install(db: &Db, scope: Scope, cat: Catalog<'_>, id: &str) -> Result<Skill, Error> {
    let page = page(cat, id).await?;
    let v = page
        .newest_compatible()
        .ok_or_else(|| Error::field("skill", "skill_incompatible"))?;
    let (_, pkg) = cat.download(&page, &v.version).await.map_err(remote_error)?;
    pkg.manifest
        .compatible_skill()
        .map_err(|_| Error::field("skill", "skill_incompatible"))?;
    let Folder { parsed, files, .. } = folder(&pkg)?;
    let draft = parsed.draft.checked()?;
    let mut origin = parsed.origin;
    for (k, value) in [
        ("app_id", json!(pkg.manifest.id)),
        ("version", json!(pkg.manifest.version)),
        ("title", json!(manifest::localized(&pkg.manifest.name, "en"))),
        ("author", json!(pkg.manifest.author.name)),
        ("license", json!(pkg.manifest.license)),
        ("category", json!(pkg.manifest.categories.first())),
        ("checksum", json!(pkg.checksum)),
        ("signer", json!(pkg.signer)),
        ("registry", json!(cat.source.url)),
    ] {
        origin[k] = value;
    }

    let mut tx = db.scoped(scope).await?;
    let blocked: Option<String> = sqlx::query_scalar(
        "SELECT reason FROM app_blocks WHERE app_id = $1 OR checksum = $2 OR signer = $3 LIMIT 1",
    )
    .bind(&pkg.manifest.id)
    .bind(&pkg.checksum)
    .bind(&pkg.signer)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    if blocked.is_some() {
        return Err(Error::field("skill", "skill_blocked"));
    }
    let had: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM skills WHERE source = 'catalog' AND origin ->> 'app_id' = $1")
            .bind(&pkg.manifest.id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?;
    let skill = match had {
        Some(had) => skills::replace(&mut tx, had, &draft, &origin).await?,
        None => skills::create(&mut tx, scope, draft, "catalog", origin).await?,
    };
    skill_files::check(&files, &skill.instructions)?;
    skill_files::set(&mut tx, scope, skill.id, &files).await?;
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("skill"),
            target_id: Some(skill.id.to_string()),
            metadata: json!({"app_id": pkg.manifest.id, "version": pkg.manifest.version,
                             "checksum": pkg.checksum, "registry": cat.source.url, "update": had.is_some()}),
            ..AuditEntry::new("skill.installed_from_catalog", "success")
        },
    )
    .await?;
    // They have the version they were told about.
    bragnan_notify::follow::settled(&mut tx, &format!("apps.new_version:{}", pkg.manifest.id)).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(skill)
}

/// The person's skills that came from the catalog: catalog id → (skill id, version, status).
pub async fn installed(tx: &mut Tx) -> Result<BTreeMap<String, (Uuid, String, String)>, Error> {
    let rows: Vec<(Uuid, Value, String)> =
        sqlx::query_as("SELECT id, origin, status FROM skills WHERE source = 'catalog'")
            .fetch_all(&mut **tx)
            .await
            .map_err(db_err)?;
    Ok(rows
        .into_iter()
        .filter_map(|(id, origin, status)| {
            let text = |k: &str| origin[k].as_str().map(str::to_owned);
            Some((text("app_id")?, (id, text("version")?, status)))
        })
        .collect())
}

/// What to say when the catalog or the rules refuse, for the assistant.
pub fn explain(e: &Error) -> String {
    match e.fields.first().map(|f| f.code.as_str()).unwrap_or_default() {
        "skill_not_yours" => {
            "This skill came from Bragnan or from the catalog: only its author publishes it.".into()
        }
        "skill_to_review" => "The person has not approved this skill yet.".into(),
        "taken" => "The person already has a skill with this name: rename or delete it first.".into(),
        "invalid_license" => {
            "This license does not exist: give an identifier of the SPDX list, such as CC-BY-4.0, CC0-1.0, \
             MIT or Apache-2.0."
                .into()
        }
        "skill_incompatible" => "No version of this skill works with this Bragnan.".into(),
        "skill_blocked" => "The administrators blocked this skill or its publisher.".into(),
        "publishing_off" => "Publishing to the catalog is turned off on this instance.".into(),
        "publishing_admins_only" => "Only the administrators of this instance publish to the catalog.".into(),
        c if c.starts_with("catalog_") => format!("The catalog could not be used: {}", e.message),
        _ if e.kind == ErrorKind::NotFound => "There is no such skill.".into(),
        _ => e.message.clone(),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use time::OffsetDateTime;

    fn skill() -> Skill {
        Skill {
            id: Uuid::nil(),
            name: "weekly-review".into(),
            description: "Closes the week.".into(),
            instructions: "1. List the tasks.".into(),
            tools: vec!["list_tasks".into()],
            source: "user".into(),
            origin: json!({}),
            status: Status::Active,
            version: 1,
            created_at: OffsetDateTime::UNIX_EPOCH,
            updated_at: OffsetDateTime::UNIX_EPOCH,
            reviewed_at: None,
            changed_by: "user".into(),
            change_reason: None,
            restored_from: None,
            changed_at: OffsetDateTime::UNIX_EPOCH,
        }
    }

    #[test]
    fn a_skill_is_published_under_a_license_that_exists() {
        let with = |l: &str| Details {
            license: l.into(),
            ..details()
        };
        check(&with("CC-BY-4.0")).unwrap();
        for l in ["", "whatever", "my own"] {
            assert!(check(&with(l)).is_err(), "{l}");
        }
    }

    fn details() -> Details {
        Details {
            title: "Weekly review".into(),
            version: "1.0.0".into(),
            categories: vec!["productivity".into()],
            license: "Apache-2.0".into(),
            author: "Ada".into(),
            notes: String::new(),
        }
    }

    #[test]
    fn a_published_skill_reads_back_the_same() {
        let (key, public) = package::generate_key().unwrap();
        let own = vec![
            SkillFile {
                path: "references/format.md".into(),
                content: "# Format\n".into(),
            },
            SkillFile {
                path: "scripts/run.sh".into(),
                content: "echo hi\n".into(),
            },
        ];
        let id = catalog_id(&public, "weekly-review");
        assert!(manifest::valid_id(&id), "{id}");
        let (_, pkg) = package::pack(files(&id, &skill(), &own, &details()).unwrap(), Some(&key)).unwrap();
        pkg.manifest.check_catalog().unwrap();
        pkg.manifest.compatible_skill().unwrap();
        assert!(pkg.manifest.compatible().is_err(), "never installed as an app");
        let f = folder(&pkg).unwrap();
        assert_eq!(f.parsed.draft.instructions, "1. List the tasks.");
        assert_eq!(f.parsed.draft.tools, vec!["list_tasks"]);
        assert_eq!(f.parsed.origin["category"], "productivity");
        assert_eq!(f.files, own);
        let page = String::from_utf8(pkg.file("README.md").unwrap().to_vec()).unwrap();
        assert!(page.contains("1. List the tasks.") && page.contains("scripts/run.sh"));
    }

    #[test]
    fn the_next_version_follows_the_last_one_sent() {
        let sent = |v: &str| Publication {
            id: Uuid::nil(),
            kind: "skill".into(),
            draft_id: None,
            skill_id: Some(Uuid::nil()),
            app_id: "a.b".into(),
            version: v.into(),
            status: "accepted".into(),
            reason: None,
            created_at: OffsetDateTime::UNIX_EPOCH,
            checked_at: OffsetDateTime::UNIX_EPOCH,
        };
        assert_eq!(next_version(&[], Uuid::nil()), "1.0.0");
        assert_eq!(
            next_version(&[sent("1.2.0"), sent("1.10.3")], Uuid::nil()),
            "1.11.0"
        );
    }
}

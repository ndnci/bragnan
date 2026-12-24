//! The Apps screen's server side (ADR-0065): bringing an app from the catalog onto the instance,
//! who may do it, what members ask the administrators for, and what people publish to the catalog.
//!
//! - **Bringing** downloads a version the catalog attests and adds it to the instance catalogue
//!   (`app_packages`, source `registry`). Administrators always may. Members may only when an
//!   administrator turned it on, and up to a number of apps per workspace: the database checks
//!   both in the same statement as the insert (`app_member_add_package`).
//! - **Installing** stays per person (`catalog::install`): what one person installs, the data it
//!   keeps, its secrets and the permissions they accepted never reach anyone else.
//! - **Requests**: a member who may not bring an app asks for it; administrators are notified, and
//!   the members are told when it is installed or declined.
//! - **Publishing** sends the last build of a person's draft, signed with their publisher key, to
//!   the catalog; the request itself is signed with the instance key. The catalog's reviewers
//!   decide; the state is read again when the person looks and, less and less often, by the worker
//!   ([`check_publications`]), and the person is told of the decision.

use bragnan_core::access::Capability;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err, sqlx, tries};
use bragnan_notify::{New, Priority, follow, notify_system, text};
use bragnan_vault::Envelope;
use serde::Serialize;
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{
    catalog::{self, PackageInfo, Source, Trust},
    drafts, limits,
    manifest::{self, Manifest},
    package,
    remote::{self, Catalog, InstanceSigner, RemoteError},
    review,
    runtime::Runtime,
};

/// Who may bring apps from the catalog onto the instance.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
pub struct Policy {
    /// Members may install apps the instance does not have yet (administrators always may).
    pub members_install: bool,
    /// How many apps the members of a workspace may bring, in all.
    pub member_limit: i32,
    /// How many they brought.
    pub member_apps: i32,
    /// Who may send apps to the catalog (ADR-0077).
    pub publishers: limits::Publishers,
}

impl Policy {
    /// Whether this person may bring one more app onto the instance now.
    pub fn may_bring(&self, admin: bool) -> bool {
        admin || (self.members_install && self.member_apps < self.member_limit)
    }

    /// Whether this person may send apps to the catalog at all (quotas are checked on sending).
    pub fn may_publish(&self, admin: bool) -> bool {
        self.publishers.allows(admin)
    }
}

/// The code the interface translates when the catalog fails.
pub fn remote_error(e: RemoteError) -> Error {
    let mut err = Error::field("app", &format!("catalog_{}", e.code()));
    if e == RemoteError::Unreachable {
        // Nothing is wrong with what was asked: the same thing works once the catalog answers.
        err.kind = ErrorKind::Unavailable;
        err.message = "The app catalog cannot be reached.".into();
    }
    if let RemoteError::Refused(reason) = e {
        err.message = reason;
    }
    err
}

fn incompatible(m: &Manifest) -> Result<(), Error> {
    m.compatible().map_err(|_| Error::field("app", "incompatible"))
}

pub async fn policy(tx: &mut Tx) -> Result<Policy, Error> {
    let (members_install, member_limit, member_apps, publishers): (bool, i32, i32, String) = sqlx::query_as(
        "SELECT apps_members_install, apps_member_limit, app_member_apps(), apps_publishers FROM instance_settings",
    )
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(Policy {
        members_install,
        member_limit,
        member_apps,
        publishers: limits::Publishers::parse(&publishers)
            .ok_or_else(|| Error::new(ErrorKind::Internal, "unknown publishing policy"))?,
    })
}

/// Lets members install apps or not, and how many, and says who may send apps to the catalog
/// (administrators).
pub async fn set_policy(
    db: &Db,
    scope: Scope,
    members_install: bool,
    member_limit: i32,
    publishers: Option<limits::Publishers>,
) -> Result<Policy, Error> {
    if !(0..=1000).contains(&member_limit) {
        return Err(Error::field("member_limit", "out_of_range"));
    }
    let mut tx = db.scoped(scope).await?;
    sqlx::query("SELECT set_app_install_policy($1, $2)")
        .bind(members_install)
        .bind(member_limit)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    if let Some(p) = publishers {
        sqlx::query("SELECT set_app_publishers($1)")
            .bind(p.as_str())
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
    }
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("instance"),
            metadata: json!({"members_install": members_install, "member_limit": member_limit,
                             "publishers": publishers.map(limits::Publishers::as_str)}),
            ..AuditEntry::new("app.install_policy_changed", "success")
        },
    )
    .await?;
    let p = policy(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(p)
}

/// Downloads a version from the catalog (`version`, or the newest this Bragnan can run) and adds
/// it to the instance, for an administrator or a member the policy allows. Returns the catalogue
/// entry; installing it for the person is a separate step.
pub async fn bring(
    db: &Db,
    scope: Scope,
    admin: bool,
    runtime: &Runtime,
    cat: Catalog<'_>,
    app_id: &str,
    version: Option<&str>,
) -> Result<PackageInfo, Error> {
    {
        let mut tx = db.scoped(scope).await?;
        let p = policy(&mut tx).await?;
        tx.commit().await.map_err(db_err)?;
        if !admin && !p.members_install {
            return Err(Error::field("app", "members_cannot_install"));
        }
    }
    let page = cat.app(app_id).await.map_err(remote_error)?;
    let v = match version {
        Some(v) => page
            .version(v)
            .ok_or_else(|| remote_error(RemoteError::NotFound))?,
        None => page
            .newest_compatible()
            .ok_or_else(|| Error::field("app", "incompatible"))?,
    };
    if !remote::compatible(v.bragnan.as_deref()) {
        return Err(Error::field("app", "incompatible"));
    }
    let (bytes, pkg) = cat.download(&page, &v.version).await.map_err(remote_error)?;
    incompatible(&pkg.manifest)?;
    let info = if admin {
        let info = catalog::add_package(
            db,
            scope,
            runtime,
            &Trust::default(),
            &bytes,
            Source::Registry(&cat.source.url),
        )
        .await?;
        settle_requests(db, scope, app_id, "installed").await?;
        info
    } else {
        if pkg.manifest.has_code() {
            runtime.load(&pkg)?;
        }
        let m = &pkg.manifest;
        let mut tx = db.scoped(scope).await?;
        let added: Result<bool, sqlx::Error> =
            sqlx::query_scalar("SELECT app_member_add_package($1, $2, $3, $4, $5, $6, $7, $8)")
                .bind(&pkg.checksum)
                .bind(&m.id)
                .bind(&m.version)
                .bind(serde_json::to_value(m).map_err(Error::internal)?)
                .bind(&pkg.signer)
                .bind(&cat.source.url)
                .bind(&bytes)
                .bind(bytes.len() as i64)
                .fetch_one(&mut *tx)
                .await;
        let added = match added {
            Ok(a) => a,
            Err(sqlx::Error::Database(e)) if e.code().as_deref() == Some("P0001") => {
                let code = match e.message() {
                    "members_cannot_install" => "members_cannot_install",
                    "member_app_limit" => "member_app_limit",
                    "blocked" => "blocked",
                    _ => "invalid",
                };
                return Err(Error::field("app", code));
            }
            Err(e) => return Err(db_err(e)),
        };
        if added {
            audit(
                &mut tx,
                AuditEntry {
                    tenant_id: Some(scope.tenant_id),
                    actor_type: "user",
                    actor_id: Some(scope.user_id),
                    target_type: Some("app_package"),
                    target_id: Some(pkg.checksum.clone()),
                    metadata: json!({"app_id": m.id, "version": m.version, "registry": cat.source.url, "member": true}),
                    ..AuditEntry::new("app.package_added", "success")
                },
            )
            .await?;
        }
        let info = catalog::package(&mut tx, &pkg.checksum).await?;
        tx.commit().await.map_err(db_err)?;
        info
    };
    Ok(info)
}

/// A member's request for an app.
#[derive(Debug, Clone, Serialize)]
pub struct Request {
    pub id: Uuid,
    pub user_id: Uuid,
    pub user_name: String,
    pub app_id: String,
    pub note: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// Open requests the caller may see: their own, or every one in the workspace for administrators.
pub async fn requests(tx: &mut Tx) -> Result<Vec<Request>, Error> {
    let rows: Vec<(Uuid, Uuid, String, String, String, OffsetDateTime)> = sqlx::query_as(
        "SELECT id, user_id, user_name, app_id, note, created_at FROM app_requests
         WHERE status = 'pending' ORDER BY created_at",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let out = rows
        .into_iter()
        .map(|(id, user_id, user_name, app_id, note, created_at)| Request {
            id,
            user_id,
            user_name,
            app_id,
            note,
            created_at,
        })
        .collect();
    Ok(out)
}

/// Asks the administrators for an app (`name` is the app's English name, for their notification).
pub async fn request(
    db: &Db,
    scope: Scope,
    app_id: &str,
    name: &manifest::Localized,
    note: &str,
) -> Result<Request, Error> {
    if !manifest::valid_id(app_id) {
        return Err(Error::field("app", "invalid"));
    }
    let note: String = note.trim().chars().take(500).collect();
    let mut tx = db.scoped(scope).await?;
    let id = Uuid::now_v7();
    let inserted = sqlx::query(
        "INSERT INTO app_requests (id, tenant_id, user_id, user_name, app_id, note)
         VALUES ($1, $2, $3, COALESCE((SELECT display_name FROM users WHERE id = app_user()), ''), $4, $5)
         ON CONFLICT (tenant_id, user_id, app_id) WHERE status = 'pending' DO NOTHING",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(app_id)
    .bind(&note)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    if inserted == 0 {
        return Err(Error::field("app", "already_requested"));
    }
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("app"),
            target_id: Some(app_id.to_owned()),
            ..AuditEntry::new("app.requested", "success")
        },
    )
    .await?;
    let mine = requests(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    let r = mine
        .into_iter()
        .find(|r| r.id == id)
        .ok_or_else(Error::not_found)?;
    let admins = bragnan_db::who_can(db.system(), Capability::Apps, Some(scope.tenant_id)).await?;
    for (admin, locale) in admins {
        let t = text::texts(&locale);
        notify_system(
            db.system(),
            New {
                user_id: admin,
                kind: "apps.request",
                title: text::fill(
                    t.app_request_title,
                    &[
                        ("name", &r.user_name),
                        ("app", manifest::localized(name, &locale)),
                    ],
                ),
                body: Some(if note.is_empty() {
                    t.app_request_body.to_owned()
                } else {
                    format!("{note}\n\n{}", t.app_request_body)
                }),
                subject: json!({"kind": "app", "id": app_id}),
                priority: Priority::Normal,
                group_key: Some("apps.request".into()),
                dedup_key: Some(format!("apps.request:{}", r.id)),
            },
        )
        .await?;
    }
    Ok(r)
}

/// Declines the open requests for an app (administrators).
pub async fn decline(db: &Db, scope: Scope, app_id: &str) -> Result<(), Error> {
    settle_requests(db, scope, app_id, "declined").await
}

/// Closes the open requests for an app and tells the people who asked.
async fn settle_requests(db: &Db, scope: Scope, app_id: &str, status: &str) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    let asked: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "UPDATE app_requests SET status = $2, decided_by = $3, decided_at = now()
         WHERE app_id = $1 AND status = 'pending' RETURNING id, user_id",
    )
    .bind(app_id)
    .bind(status)
    .bind(scope.user_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    if asked.is_empty() {
        return tx.commit().await.map_err(db_err);
    }
    let name: Option<serde_json::Value> = sqlx::query_scalar(
        "SELECT manifest -> 'name' FROM app_packages WHERE app_id = $1 AND owner IS NULL ORDER BY added_at DESC LIMIT 1",
    )
    .bind(app_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    let name: manifest::Localized = name
        .and_then(|n| serde_json::from_value(n).ok())
        .unwrap_or_else(|| [("en".to_owned(), app_id.to_owned())].into());
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("app"),
            target_id: Some(app_id.to_owned()),
            metadata: json!({"requests": asked.len(), "status": status}),
            ..AuditEntry::new("app.requests_settled", "success")
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    let told: Vec<String> = asked.iter().map(|(id, _)| format!("apps.request:{id}")).collect();
    follow::settled_for_everyone(db.system(), &told).await?;
    for (_, user) in asked {
        let locale: Option<String> = sqlx::query_scalar("SELECT locale FROM users WHERE id = $1")
            .bind(user)
            .fetch_optional(db.system())
            .await
            .map_err(db_err)?;
        let locale = locale.unwrap_or_else(|| "en".into());
        let t = text::texts(&locale);
        let app = manifest::localized(&name, &locale);
        let (title, body) = if status == "installed" {
            (
                text::fill(t.app_ready_title, &[("app", app)]),
                Some(t.app_ready_body.to_owned()),
            )
        } else {
            (text::fill(t.app_declined_title, &[("app", app)]), None)
        };
        notify_system(
            db.system(),
            New {
                user_id: user,
                kind: "apps.request_settled",
                title,
                body,
                subject: json!({"kind": "app", "id": app_id}),
                priority: Priority::Normal,
                group_key: None,
                dedup_key: Some(format!("apps.request_settled:{app_id}:{user}:{status}")),
            },
        )
        .await?;
    }
    Ok(())
}

/// What a person sent to the catalog.
#[derive(Debug, Clone, Serialize)]
pub struct Publication {
    pub id: Uuid,
    /// `app` or `skill`.
    pub kind: String,
    pub draft_id: Option<Uuid>,
    pub skill_id: Option<Uuid>,
    pub app_id: String,
    pub version: String,
    /// `pending`, `accepted` or `refused`.
    pub status: String,
    pub reason: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub checked_at: OffsetDateTime,
}

type PublicationRow = (
    Uuid,
    String,
    Option<Uuid>,
    Option<Uuid>,
    String,
    String,
    String,
    Option<String>,
    OffsetDateTime,
    OffsetDateTime,
    String,
);

fn publication(r: PublicationRow) -> (Publication, String) {
    let (id, kind, draft_id, skill_id, app_id, version, status, reason, created_at, checked_at, remote_id) =
        r;
    (
        Publication {
            id,
            kind,
            draft_id,
            skill_id,
            app_id,
            version,
            status,
            reason,
            created_at,
            checked_at,
        },
        remote_id,
    )
}

/// Sends the last build of a draft to the catalog, signed with the person's publisher key. The
/// person confirmed it; callers ask every time.
#[allow(clippy::too_many_arguments)]
pub async fn publish(
    db: &Db,
    env: &Envelope,
    scope: Scope,
    cat: Catalog<'_>,
    signer: &InstanceSigner<'_>,
    draft_id: Uuid,
    notes: &str,
    keep_personal: bool,
) -> Result<Publication, Error> {
    let (d, bytes) = drafts::signed_package(db, env, scope, draft_id).await?;
    let pkg = package::read(&bytes)?;
    pkg.manifest.check_catalog().map_err(|e| {
        let mut err = Error::field("app", "not_publishable");
        err.message = e.to_string();
        err
    })?;
    let review = review::gate(&d, keep_personal)?.sent();
    let from = From::Draft(d.id, review);
    send(db, scope, cat, signer, &pkg, &bytes, notes, from).await
}

/// What a package was made from.
#[derive(Debug, Clone)]
pub enum From {
    /// With what its security review found, for the catalog's reviewers.
    Draft(Uuid, Value),
    Skill(Uuid),
}

/// Sends a signed package to the catalog and keeps where it stands.
#[allow(clippy::too_many_arguments)]
pub async fn send(
    db: &Db,
    scope: Scope,
    cat: Catalog<'_>,
    signer: &InstanceSigner<'_>,
    pkg: &package::Package,
    bytes: &[u8],
    notes: &str,
    from: From,
) -> Result<Publication, Error> {
    let (draft, skill, review) = match from {
        From::Draft(id, review) => (Some(id), None, Some(review)),
        From::Skill(id) => (None, Some(id), None),
    };
    let notes: String = notes.trim().chars().take(4000).collect();
    // Who may publish and how often (ADR-0077), checked under a lock held until this one is
    // stored: two sent at once cannot both take the last place.
    let mut tx = db.scoped(scope).await?;
    limits::check_publication(&mut tx).await?;
    let p = cat
        .publish(signer, bytes, &notes, review.as_ref())
        .await
        .map_err(remote_error)?;
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO app_publications (id, tenant_id, user_id, draft_id, app_id, version, registry, remote_id, status, reason,
                                       kind, skill_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(draft)
    .bind(&pkg.manifest.id)
    .bind(&pkg.manifest.version)
    .bind(&cat.source.url)
    .bind(&p.id)
    .bind(&p.status)
    .bind(&p.reason)
    .bind(pkg.manifest.kind.as_str())
    .bind(skill)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("app_publication"),
            target_id: Some(id.to_string()),
            metadata: json!({"draft": draft, "skill": skill, "app_id": pkg.manifest.id, "version": pkg.manifest.version,
                             "checksum": pkg.checksum, "registry": cat.source.url}),
            ..AuditEntry::new("app.published_to_catalog", "success")
        },
    )
    .await?;
    let out = load_publications(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    out.into_iter()
        .map(|(p, _)| p)
        .find(|p| p.id == id)
        .ok_or_else(Error::not_found)
}

async fn load_publications(tx: &mut Tx) -> Result<Vec<(Publication, String)>, Error> {
    let rows: Vec<PublicationRow> = sqlx::query_as(
        "SELECT id, kind, draft_id, skill_id, app_id, version, status, reason, created_at, checked_at, remote_id
         FROM app_publications ORDER BY created_at DESC LIMIT 100",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(rows.into_iter().map(publication).collect())
}

/// The person's publications, newest first. Those still waiting are asked about again (at most
/// once a minute each) when a catalog is configured; a catalog that cannot be reached leaves
/// them as they were.
pub async fn publications(
    db: &Db,
    scope: Scope,
    cat: Option<Catalog<'_>>,
    signer: Option<&InstanceSigner<'_>>,
) -> Result<Vec<Publication>, Error> {
    let mut tx = db.scoped(scope).await?;
    let mut list = load_publications(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    let (Some(cat), Some(signer)) = (cat, signer) else {
        return Ok(list.into_iter().map(|(p, _)| p).collect());
    };
    let now = OffsetDateTime::now_utc();
    for (p, remote_id) in &mut list {
        if p.status != "pending" || now - p.checked_at < time::Duration::minutes(1) {
            continue;
        }
        let Ok(fresh) = cat.publication(signer, remote_id).await else {
            continue;
        };
        settle_publication(db, p.id, &fresh).await?;
        p.status = fresh.status;
        p.reason = fresh.reason;
        p.checked_at = now;
    }
    Ok(list.into_iter().map(|(p, _)| p).collect())
}

/// The failures in a row of the catalog, for [`check_publications`].
const CATALOG_TRIES: &str = "publications:catalog";
/// Asked about at each look.
const PUBLICATIONS_PER_LOOK: i64 = 20;

/// Asks the catalog about the publications that wait for a decision, and tells their authors. Rarer as
/// one gets older: people decide, in minutes or in days. After three months it is asked only when its
/// author opens the list. A catalog that does not answer is tried a limited number of times
/// (ADR-0127). Returns how many were decided.
pub async fn check_publications(
    db: &Db,
    cat: Catalog<'_>,
    signer: &InstanceSigner<'_>,
) -> Result<usize, Error> {
    let due: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, remote_id FROM app_publications
         WHERE status = 'pending' AND registry = $1 AND created_at > now() - interval '90 days'
           AND checked_at < now() - CASE WHEN created_at > now() - interval '1 hour' THEN interval '5 minutes'
                                         WHEN created_at > now() - interval '1 day' THEN interval '30 minutes'
                                         ELSE interval '3 hours' END
         ORDER BY checked_at LIMIT $2",
    )
    .bind(&cat.source.url)
    .bind(PUBLICATIONS_PER_LOOK)
    .fetch_all(db.system())
    .await
    .map_err(db_err)?;
    if due.is_empty() || !tries::may(db.system(), CATALOG_TRIES).await? {
        return Ok(0);
    }
    let mut decided = 0;
    for (id, remote_id) in due {
        let fresh = match cat.publication(signer, &remote_id).await {
            Ok(fresh) => fresh,
            Err(RemoteError::Unreachable) => {
                tries::failed(
                    db.system(),
                    CATALOG_TRIES,
                    "the catalog cannot be reached",
                    tries::PATIENT,
                )
                .await?;
                return Ok(decided);
            }
            Err(e) => {
                // It answers, but not about this one: asked again when its next look is due.
                tracing::warn!(publication = %id, error = %e, "the catalog does not say where a publication stands");
                sqlx::query("UPDATE app_publications SET checked_at = now() WHERE id = $1")
                    .bind(id)
                    .execute(db.system())
                    .await
                    .map_err(db_err)?;
                continue;
            }
        };
        if settle_publication(db, id, &fresh).await? {
            decided += 1;
        }
    }
    tries::worked(db.system(), CATALOG_TRIES).await?;
    Ok(decided)
}

/// The failures in a row of the catalog, for [`tell_new_versions`].
const NEWS_TRIES: &str = "app_updates:catalog";

/// An app or a skill somebody uses: whose it is, and the version they have.
#[derive(sqlx::FromRow)]
struct Held {
    user_id: Uuid,
    locale: String,
    app_id: String,
    version: String,
    signer: Option<String>,
    /// Whether they may bring a version the instance does not have.
    may_bring: bool,
}

/// Tells people that an app or a skill they use has a new version, once for each version: from the
/// instance, or from the catalog when they may bring it. Nothing for an app that is turned off or kept
/// at its version. A catalog that does not answer is tried a limited number of times (ADR-0127).
/// Returns how many messages were left.
pub async fn tell_new_versions(db: &Db, cat: Option<Catalog<'_>>) -> Result<usize, Error> {
    let apps: Vec<Held> = sqlx::query_as(
        "SELECT i.user_id, coalesce(u.locale, 'en') AS locale, i.app_id, p.version, p.signer,
                u.id IN (SELECT id FROM users_who_can('apps'))
                OR (s.apps_members_install AND s.apps_member_limit > (
                    SELECT count(DISTINCT b.app_id) FROM app_packages b JOIN users m ON m.id = b.added_by
                    JOIN roles r ON r.id = m.role_id
                    WHERE b.owner IS NULL AND b.source = 'registry' AND m.tenant_id = u.tenant_id
                      AND NOT ('apps' = ANY (r.capabilities)))) AS may_bring
         FROM app_installs i
         JOIN app_packages p ON p.checksum = i.checksum
         JOIN users u ON u.id = i.user_id
         CROSS JOIN instance_settings s
         WHERE i.enabled AND NOT i.pinned AND p.owner IS NULL AND u.disabled_at IS NULL",
    )
    .fetch_all(db.system())
    .await
    .map_err(db_err)?;
    let skills: Vec<Held> = sqlx::query_as(
        "SELECT k.user_id, coalesce(u.locale, 'en') AS locale, k.origin ->> 'app_id' AS app_id,
                k.origin ->> 'version' AS version, k.origin ->> 'signer' AS signer, true AS may_bring
         FROM skills k JOIN users u ON u.id = k.user_id
         WHERE k.source = 'catalog' AND k.status <> 'disabled' AND u.disabled_at IS NULL
           AND k.origin ->> 'app_id' IS NOT NULL AND k.origin ->> 'version' IS NOT NULL",
    )
    .fetch_all(db.system())
    .await
    .map_err(db_err)?;
    if apps.is_empty() && skills.is_empty() {
        return Ok(0);
    }
    let mut told = 0;
    let here = on_instance(db).await?;
    let mut there: [Vec<remote::RemoteApp>; 2] = [Vec::new(), Vec::new()];
    if let Some(cat) = cat
        && tries::may(db.system(), NEWS_TRIES).await?
    {
        let ids = |list: &[Held]| -> Vec<String> {
            let set: std::collections::BTreeSet<&String> =
                list.iter().filter(|h| h.may_bring).map(|h| &h.app_id).collect();
            set.into_iter().cloned().collect()
        };
        let asked = async {
            Ok::<_, RemoteError>([
                cat.newest(manifest::Kind::App, &ids(&apps)).await?,
                cat.newest(manifest::Kind::Skill, &ids(&skills)).await?,
            ])
        };
        match asked.await {
            Ok(found) => {
                there = found;
                tries::worked(db.system(), NEWS_TRIES).await?;
            }
            Err(e) => {
                tries::failed(db.system(), NEWS_TRIES, &e.to_string(), tries::PATIENT).await?;
            }
        }
    }
    let [new_apps, new_skills] = &there;
    for (held, found, subject) in [(&apps, new_apps, "app"), (&skills, new_skills, "catalog_skill")] {
        for h in held {
            let catalog = found
                .iter()
                .filter(|a| h.may_bring && remote::compatible(a.latest.bragnan.as_deref()))
                .filter(|a| a.id == h.app_id || a.replaces.as_ref() == Some(&h.app_id))
                .map(|a| Newer {
                    app_id: &a.id,
                    version: &a.latest.version,
                    name: &a.name,
                });
            let local = here
                .iter()
                .filter(|p| p.app_id == h.app_id || (p.replaces(h) && p.signer == h.signer))
                .filter(|_| subject == "app")
                .map(|p| Newer {
                    app_id: &p.app_id,
                    version: &p.version,
                    name: &p.name.0,
                });
            // Under another name, any version is a new one: it is what the app is called from now on.
            let best = catalog
                .chain(local)
                .filter(|n| n.app_id != h.app_id || semver_of(n.version) > semver_of(&h.version))
                .max_by_key(|n| (n.app_id != h.app_id, semver_of(n.version)));
            if let Some(n) = best {
                told += usize::from(tell(db, h, &n, subject).await?);
            }
        }
    }
    Ok(told)
}

/// A version somebody does not have yet.
struct Newer<'a> {
    app_id: &'a str,
    version: &'a str,
    name: &'a manifest::Localized,
}

/// The newest version of each app of the instance that may be installed.
#[derive(sqlx::FromRow)]
struct Here {
    app_id: String,
    version: String,
    signer: Option<String>,
    name: sqlx::types::Json<manifest::Localized>,
    bragnan: Option<String>,
    replaces: Option<String>,
}

impl Here {
    fn replaces(&self, h: &Held) -> bool {
        self.signer.is_some() && self.replaces.as_ref() == Some(&h.app_id)
    }
}

async fn on_instance(db: &Db) -> Result<Vec<Here>, Error> {
    let all: Vec<Here> = sqlx::query_as(
        "SELECT app_id, version, signer, manifest -> 'name' AS name, manifest ->> 'bragnan' AS bragnan,
                manifest ->> 'replaces' AS replaces
         FROM app_packages WHERE owner IS NULL AND app_block_reason(checksum) IS NULL",
    )
    .fetch_all(db.system())
    .await
    .map_err(db_err)?;
    Ok(all
        .into_iter()
        .filter(|p| remote::compatible(p.bragnan.as_deref()))
        .collect())
}

fn semver_of(v: &str) -> semver::Version {
    semver::Version::parse(v).unwrap_or_else(|_| semver::Version::new(0, 0, 0))
}

async fn tell(db: &Db, h: &Held, n: &Newer<'_>, subject: &str) -> Result<bool, Error> {
    let t = text::texts(&h.locale);
    let name = manifest::localized(n.name, &h.locale);
    notify_system(
        db.system(),
        New {
            user_id: h.user_id,
            kind: "apps.new_version",
            title: text::fill(t.new_version_title, &[("app", name), ("version", n.version)]),
            body: Some(t.new_version_body.to_owned()),
            subject: json!({"kind": subject, "id": h.app_id}),
            priority: Priority::Low,
            group_key: Some("apps.new_version".into()),
            dedup_key: Some(format!(
                "apps.new_version:{}:{}:{}",
                n.app_id, n.version, h.user_id
            )),
        },
    )
    .await
    .map(|id| id.is_some())
}

/// Whose publication it is and what was sent, to tell them.
#[derive(sqlx::FromRow)]
struct Settled {
    user_id: Uuid,
    draft_id: Option<Uuid>,
    skill_id: Option<Uuid>,
    app_id: String,
    version: String,
    skill: Option<String>,
    locale: String,
}

/// Keeps what the catalog answered. Once it is decided, its author is told, with the reason of a refusal.
async fn settle_publication(db: &Db, id: Uuid, fresh: &remote::Publication) -> Result<bool, Error> {
    let decided = fresh.status != "pending";
    let row: Option<Settled> = sqlx::query_as(
        "WITH p AS (UPDATE app_publications SET status = $2, reason = $3, checked_at = now()
                    WHERE id = $1 AND status = 'pending' RETURNING *)
         SELECT p.user_id, p.draft_id, p.skill_id, p.app_id, p.version, s.name AS skill,
                coalesce(u.locale, 'en') AS locale
         FROM p JOIN users u ON u.id = p.user_id LEFT JOIN skills s ON s.id = p.skill_id",
    )
    .bind(id)
    .bind(&fresh.status)
    .bind(&fresh.reason)
    .fetch_optional(db.system())
    .await
    .map_err(db_err)?;
    // Somebody else asked at the same time, and told them.
    let Some(p) = row.filter(|_| decided) else {
        return Ok(false);
    };
    let name = match (&p.skill, p.draft_id) {
        (Some(skill), _) => skill.clone(),
        (None, Some(draft)) => drafts::name(db.system(), draft).await?.map_or_else(
            || p.app_id.clone(),
            |n| manifest::localized(&n, &p.locale).to_owned(),
        ),
        (None, None) => p.app_id.clone(),
    };
    let t = text::texts(&p.locale);
    let accepted = fresh.status == "accepted";
    let (title, body) = if accepted {
        (t.published_title, Some(t.catalog_accepted_body.to_owned()))
    } else {
        (
            t.rejected_title,
            fresh
                .reason
                .as_deref()
                .map(|r| text::fill(t.catalog_refused_body, &[("reason", r)])),
        )
    };
    let subject = match (p.skill_id, p.draft_id) {
        (Some(skill), _) => json!({"kind": "skill", "id": skill}),
        (None, Some(draft)) => json!({"kind": "app_draft", "id": draft}),
        (None, None) => json!({"kind": "app", "id": p.app_id}),
    };
    notify_system(
        db.system(),
        New {
            user_id: p.user_id,
            kind: "apps.publication_settled",
            title: text::fill(title, &[("app", &name), ("version", &p.version)]),
            body,
            subject,
            priority: Priority::Normal,
            group_key: None,
            dedup_key: Some(format!("apps.publication_settled:{id}")),
        },
    )
    .await?;
    Ok(true)
}

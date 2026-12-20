//! Asking for a feature of the code sandbox that is off (ADR-0091). Features stay off until an
//! administrator wants them; when a request needs one, the assistant says so instead of giving up:
//! an administrator turns it on from the conversation, anyone else sends the administrators a
//! request, which they accept or decline in one click. Nothing here turns a feature on without an
//! administrator: the database refuses it (`set_sandbox_features`).

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err, sqlx};
use bragnan_notify::{New, Priority, notify_system, text};
use bragnan_sandbox::client::{Health, Image, SandboxClient};
use bragnan_sandbox::images::ImageState;
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::sandbox_features::{self as features, Features};

/// The longest note kept with a request.
pub const MAX_NOTE: usize = 500;

/// What may be off on an instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = SandboxFeature)]
pub enum Feature {
    /// The code sandbox itself, which the others need.
    Code,
    Internet,
    Browser,
    AppBuilds,
    Workshop,
}

impl Feature {
    pub const ALL: [Self; 5] = [
        Self::Code,
        Self::Internet,
        Self::Browser,
        Self::AppBuilds,
        Self::Workshop,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Code => "code",
            Self::Internet => "internet",
            Self::Browser => "browser",
            Self::AppBuilds => "app_builds",
            Self::Workshop => "workshop",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.as_str() == s)
    }

    /// What it gives, for the model.
    pub fn gives(self) -> &'static str {
        match self {
            Self::Code => "running programs (calculations, file conversions, charts)",
            Self::Internet => "programs that reach the internet",
            Self::Browser => "a browser to read and use web pages",
            Self::AppBuilds => "building apps in Rust",
            Self::Workshop => "the workshop, where software is installed and kept",
        }
    }

    /// Its name for people, in their language.
    pub fn name(self, locale: &str) -> &'static str {
        let at = Self::ALL.iter().position(|f| *f == self).unwrap_or_default();
        text::texts(locale).features[at]
    }

    /// Whether it is on. `installed`: the instance has a code sandbox.
    pub fn is_on(self, on: Features, installed: bool) -> bool {
        installed
            && match self {
                Self::Code => true,
                Self::Internet => on.internet,
                Self::Browser => on.browser,
                Self::AppBuilds => on.app_builds,
                Self::Workshop => on.workshop,
            }
    }

    /// `on` with this one too, and what it needs.
    pub fn added_to(self, on: Features) -> Features {
        match self {
            Self::Code => on,
            Self::Internet => Features { internet: true, ..on },
            // The browser reaches pages through the sandbox's internet access.
            Self::Browser => Features {
                internet: true,
                browser: true,
                ..on
            },
            Self::AppBuilds => Features {
                app_builds: true,
                ..on
            },
            Self::Workshop => Features { workshop: true, ..on },
        }
    }

    fn image(self) -> Option<Image> {
        match self {
            Self::Code | Self::Internet => None,
            Self::Browser => Some(Image::Browser),
            Self::AppBuilds => Some(Image::Build),
            Self::Workshop => Some(Image::Workshop),
        }
    }

    /// Why this server cannot have it, whoever asks; `None` when it can.
    pub fn impossible(self, h: &Health) -> Option<&'static str> {
        match self {
            Self::Internet | Self::Browser if !h.network => {
                Some("This server's sandbox allows no site (BRAGNAN_SANDBOX_EGRESS_ALLOW).")
            }
            Self::Workshop if h.workshop_image.is_none() => Some(
                "This server's sandbox has no workshop: it needs gVisor and a workshop image \
                 (docs/operations/sandbox.md).",
            ),
            _ if self.image().is_some_and(|i| h.image(i).is_none()) => {
                Some("This server's sandbox has no image for it (docs/operations/sandbox.md).")
            }
            _ => None,
        }
    }

    /// Where its software stands on the server; `None` when it needs none.
    pub fn software(self, h: &Health) -> Option<ImageState> {
        self.image().and_then(|i| h.image(i)).map(|s| s.state)
    }
}

/// The features that are off, the sandbox itself first: without it, no other matters.
pub fn off(on: Features, installed: bool) -> Vec<Feature> {
    if !installed {
        return vec![Feature::Code];
    }
    Feature::ALL
        .into_iter()
        .filter(|f| !f.is_on(on, installed))
        .collect()
}

/// A request to the administrators.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = FeatureRequest)]
pub struct Request {
    pub id: Uuid,
    pub user_id: Uuid,
    pub user_name: String,
    /// `code`, `internet`, `browser`, `app_builds` or `workshop`.
    pub feature: String,
    /// What it is for.
    pub note: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// The open requests: the person's own, and everyone's for an administrator. Oldest first.
pub async fn pending(tx: &mut Tx) -> Result<Vec<Request>, Error> {
    sqlx::query_as(
        "SELECT id, user_id, user_name, feature, note, created_at FROM feature_requests
          WHERE status = 'pending' ORDER BY created_at, id",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn is_admin(tx: &mut Tx) -> Result<bool, Error> {
    sqlx::query_scalar("SELECT app_is_instance_admin()")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)
}

/// When the person already asked for `feature` and nobody answered.
pub async fn asked_at(tx: &mut Tx, feature: Feature) -> Result<Option<OffsetDateTime>, Error> {
    sqlx::query_scalar(
        "SELECT created_at FROM feature_requests
          WHERE user_id = app_user() AND feature = $1 AND status = 'pending'",
    )
    .bind(feature.as_str())
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

/// Sends the administrators a request and notifies them. `false`: one was already open.
pub async fn ask(db: &Db, scope: Scope, feature: Feature, note: &str) -> Result<bool, Error> {
    let note: String = note.trim().chars().take(MAX_NOTE).collect();
    let id = Uuid::now_v7();
    let mut tx = db.scoped(scope).await?;
    let name: Option<String> = sqlx::query_scalar(
        "INSERT INTO feature_requests (id, tenant_id, user_id, user_name, feature, note)
         VALUES ($1, $2, $3, COALESCE((SELECT left(display_name, 200) FROM users WHERE id = app_user()), ''), $4, $5)
         ON CONFLICT (tenant_id, user_id, feature) WHERE status = 'pending' DO NOTHING
         RETURNING user_name",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(feature.as_str())
    .bind(&note)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    let Some(name) = name else {
        return Ok(false);
    };
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("feature"),
            target_id: Some(feature.as_str().to_owned()),
            ..AuditEntry::new("sandbox.feature_requested", "success")
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;

    let admins: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, locale FROM users WHERE is_instance_admin AND disabled_at IS NULL AND tenant_id = $1",
    )
    .bind(scope.tenant_id)
    .fetch_all(db.system())
    .await
    .map_err(db_err)?;
    for (admin, locale) in admins {
        let t = text::texts(&locale);
        let what = [("name", name.as_str()), ("feature", feature.name(&locale))];
        let n = New {
            user_id: admin,
            kind: "instance.feature_request",
            title: text::fill(t.feature_request_title, &what),
            body: Some(if note.is_empty() {
                t.feature_request_body.to_owned()
            } else {
                format!("{note}\n\n{}", t.feature_request_body)
            }),
            subject: json!({ "kind": "settings", "id": "instance" }),
            priority: Priority::Normal,
            group_key: Some("instance.feature_request".into()),
            dedup_key: Some(format!("instance.feature_request:{id}")),
        };
        notify_system(db.system(), n).await?;
    }
    Ok(true)
}

/// Declines the open requests for `feature` and tells who asked. Administrators only: the
/// database lets nobody else see or change them.
pub async fn decline(db: &Db, scope: Scope, feature: Feature) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    if !is_admin(&mut tx).await? {
        return Err(Error::new(
            ErrorKind::Forbidden,
            "Only instance administrators can do this.",
        ));
    }
    let asked: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "UPDATE feature_requests SET status = 'declined', decided_by = $2, decided_at = now()
          WHERE feature = $1 AND status = 'pending' RETURNING id, user_id",
    )
    .bind(feature.as_str())
    .bind(scope.user_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    if !asked.is_empty() {
        audit(
            &mut tx,
            AuditEntry {
                tenant_id: Some(scope.tenant_id),
                actor_type: "user",
                actor_id: Some(scope.user_id),
                target_type: Some("feature"),
                target_id: Some(feature.as_str().to_owned()),
                metadata: json!({ "requests": asked.len() }),
                ..AuditEntry::new("admin.sandbox.requests_declined", "success")
            },
        )
        .await?;
    }
    tx.commit().await.map_err(db_err)?;
    for (id, user) in asked {
        tell(db, id, user, feature, false).await?;
    }
    Ok(())
}

/// Closes the open requests for features that are on now, whoever turned them on and wherever, and
/// tells who asked. `by`: the administrator, when one did it just now.
pub async fn settle(db: &Db, by: Option<Scope>, on: Features, installed: bool) -> Result<(), Error> {
    let now_on: Vec<&str> = Feature::ALL
        .into_iter()
        .filter(|f| f.is_on(on, installed))
        .map(Feature::as_str)
        .collect();
    let asked: Vec<(Uuid, Uuid, String)> = sqlx::query_as(
        "UPDATE feature_requests SET status = 'accepted', decided_by = $2, decided_at = now()
          WHERE feature = ANY($1) AND status = 'pending' RETURNING id, user_id, feature",
    )
    .bind(&now_on)
    .bind(by.map(|s| s.user_id))
    .fetch_all(db.system())
    .await
    .map_err(db_err)?;
    for (id, user, feature) in asked {
        if let Some(feature) = Feature::parse(&feature) {
            tell(db, id, user, feature, true).await?;
        }
    }
    Ok(())
}

/// Tells the person who asked what the administrators decided.
async fn tell(db: &Db, id: Uuid, user: Uuid, feature: Feature, on: bool) -> Result<(), Error> {
    let locale: Option<String> = sqlx::query_scalar("SELECT locale FROM users WHERE id = $1")
        .bind(user)
        .fetch_optional(db.system())
        .await
        .map_err(db_err)?;
    let locale = locale.unwrap_or_else(|| "en".into());
    let t = text::texts(&locale);
    let what = [("feature", feature.name(&locale))];
    let (title, body) = if on {
        (t.feature_on_title, t.feature_on_body)
    } else {
        (t.feature_declined_title, t.feature_declined_body)
    };
    let n = New {
        user_id: user,
        kind: "instance.feature_settled",
        title: text::fill(title, &what),
        body: Some(body.to_owned()),
        subject: if feature == Feature::Workshop {
            json!({ "kind": "settings", "id": "workshop" })
        } else {
            json!({})
        },
        priority: Priority::Normal,
        group_key: None,
        dedup_key: Some(format!("instance.feature_settled:{id}")),
    };
    notify_system(db.system(), n).await?;
    Ok(())
}

/// Turns `feature` on for everyone, has its software downloaded, and answers who asked for it.
/// Administrators only (the database checks).
pub async fn turn_on(
    db: &Db,
    scope: Scope,
    feature: Feature,
    initial: Features,
    sandbox: &SandboxClient,
) -> Result<Features, Error> {
    let mut tx = db.scoped(scope).await?;
    let now = features::current(&mut tx, initial).await?;
    let on = features::set(&mut tx, scope, feature.added_to(now)).await?;
    tx.commit().await.map_err(db_err)?;
    tracing::warn!(feature = feature.as_str(), "code sandbox feature turned on");
    if let Some(image) = feature.image() {
        sandbox.want_image(image, true).await?;
    }
    settle(db, Some(scope), on, true).await?;
    Ok(on)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_off_and_what_turning_on_brings() {
        let none = Features::default();
        assert_eq!(off(none, false), [Feature::Code]);
        assert_eq!(off(none, true).len(), 4);
        let on = Feature::Browser.added_to(none);
        assert!(on.browser && on.internet && !on.workshop);
        assert_eq!(off(on, true), [Feature::AppBuilds, Feature::Workshop]);
        for f in Feature::ALL {
            assert_eq!(Feature::parse(f.as_str()), Some(f));
            assert!(f == Feature::Code || f.is_on(f.added_to(none), true));
        }
    }
}

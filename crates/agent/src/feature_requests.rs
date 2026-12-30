//! Asking for a feature of the code sandbox that is off (ADR-0091). Features stay off until an
//! administrator wants them; when a request needs one, the assistant says so instead of giving up:
//! an administrator turns it on from the conversation, anyone else sends the administrators a
//! request, which they accept or decline in one click. Nothing here turns a feature on without an
//! administrator: the database refuses it (`set_sandbox_features`).
//!
//! A few features are not switched on but set up, on a screen of Administration (ADR-0111): the sandbox
//! itself, a web search service, the voice service, a chat app, a science kit. Administrators are sent
//! there, and the others ask them the same way.
//!
//! What no connected service creates (images, videos, music…) is asked for the same way too (ADR-0253): a service that
//! does is added on the screen of the providers.

use bragnan_core::access::Capability;
use bragnan_core::app_links;
use bragnan_core::config::{Config, Mode};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err, sqlx};
use bragnan_notify::{New, Priority, notify_system, text};
use bragnan_providers::{ModelUse, ProviderKind};
use bragnan_sandbox::client::{Health, Image, SandboxClient};
use bragnan_sandbox::images::ImageState;
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::sandbox_features::{self as features, Features};
use crate::{media_routes, providers};

/// The longest note kept with a request.
pub const MAX_NOTE: usize = 500;

/// What may be off, or not set up, on an instance.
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
    /// A service that searches the web.
    Search,
    /// Speech, on this server.
    Voice,
    /// A chat app to talk to Bragnan from.
    ChatApp,
    /// A science kit in everyone's workshop.
    Kit,
    /// A service of models that creates it.
    Images,
    Videos,
    Music,
    Sounds,
    Speech,
}

impl Feature {
    pub const ALL: [Self; 14] = [
        Self::Code,
        Self::Internet,
        Self::Browser,
        Self::AppBuilds,
        Self::Workshop,
        Self::Search,
        Self::Voice,
        Self::ChatApp,
        Self::Kit,
        Self::Images,
        Self::Videos,
        Self::Music,
        Self::Sounds,
        Self::Speech,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Code => "code",
            Self::Internet => "internet",
            Self::Browser => "browser",
            Self::AppBuilds => "app_builds",
            Self::Workshop => "workshop",
            Self::Search => "search",
            Self::Voice => "voice",
            Self::ChatApp => "chat_app",
            Self::Kit => "kit",
            Self::Images => "images",
            Self::Videos => "videos",
            Self::Music => "music",
            Self::Sounds => "sounds",
            Self::Speech => "speech",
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
            Self::Search => "searching the web",
            Self::Voice => {
                "speech kept on this server; speaking and answers read aloud already work with the browser's"
            }
            Self::ChatApp => "talking to you from a chat app",
            Self::Kit => "a science kit in the workshop",
            Self::Images => "a service that creates images",
            Self::Videos => "a service that creates videos",
            Self::Music => "a service that creates music",
            Self::Sounds => "a service that creates sound effects",
            Self::Speech => "a service that reads a text aloud in a file",
        }
    }

    /// What a service has to create for it to be there.
    pub const fn creates(self) -> Option<ModelUse> {
        Some(match self {
            Self::Images => ModelUse::Image,
            Self::Videos => ModelUse::Video,
            Self::Music => ModelUse::Music,
            Self::Sounds => ModelUse::Sound,
            Self::Speech => ModelUse::Speech,
            _ => return None,
        })
    }

    /// What to ask for when nothing connected creates `wanted`.
    pub fn creating(wanted: ModelUse) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.creates() == Some(wanted))
    }

    /// The services that create it, by name; empty for what is not created by one.
    pub fn services(self) -> Vec<&'static str> {
        let Some(wanted) = self.creates() else {
            return Vec::new();
        };
        bragnan_providers::catalog(Mode::Production)
            .into_iter()
            .filter(|c| !matches!(c.kind, ProviderKind::OpenaiCompatible | ProviderKind::LocalModels))
            .filter(|c| bragnan_providers::media::makes(c.kind).contains(&wanted))
            .map(|c| c.label)
            .collect()
    }

    /// Its name for people, in their language.
    pub fn name(self, locale: &str) -> &'static str {
        let at = Self::ALL.iter().position(|f| *f == self).unwrap_or_default();
        text::texts(locale).features[at]
    }

    /// A feature of the code sandbox, turned on from a conversation once the sandbox is there.
    pub fn in_sandbox(self) -> bool {
        matches!(
            self,
            Self::Internet | Self::Browser | Self::AppBuilds | Self::Workshop
        )
    }

    /// Where an administrator sets it up, for what no approval turns on: the section and its address.
    pub fn set_up_in(self) -> Option<(&'static str, &'static str)> {
        let section = match self {
            Self::Code | Self::Voice => "server",
            Self::Search => "services",
            Self::ChatApp => "chatApps",
            Self::Kit => "kits",
            _ if self.creates().is_some() => "providers",
            _ => return None,
        };
        app_links::section(section).map(|path| (section, path))
    }

    /// The part of the server that brings it whole: an administrator gets its card at once.
    pub const fn part(self) -> Option<&'static str> {
        match self {
            Self::Code => Some("part.sandbox"),
            Self::Voice => Some("part.voice"),
            _ => None,
        }
    }

    /// What `propose_setting` calls it, for what an administrator sets up (ADR-0140).
    pub fn proposed_as(self) -> Option<&'static str> {
        Some(match self {
            Self::Code | Self::Voice => return self.part(),
            Self::Search => "web_search, or part.search for one on this server",
            Self::ChatApp => "telegram, slack… : find_settings has them all",
            _ => return None,
        })
    }

    /// What the role of an administrator must cover to set it up or turn it on.
    pub fn capability(self) -> Capability {
        self.set_up_in()
            .and_then(|(section, _)| crate::settings_catalog::needs(section))
            .unwrap_or(Capability::Features)
    }

    /// Whether it is on. A chat app and a kit are one among many: an administrator says when the one
    /// asked for is there. What a service creates is in the database: [`created`] knows.
    pub fn is_on(self, here: &Here) -> bool {
        let on = here.features;
        match self {
            Self::Code => here.sandbox,
            Self::Internet => here.sandbox && on.internet,
            Self::Browser => here.sandbox && on.browser,
            Self::AppBuilds => here.sandbox && on.app_builds,
            Self::Workshop => here.sandbox && on.workshop,
            Self::Search => here.setup.search,
            Self::Voice => here.setup.voice,
            Self::ChatApp
            | Self::Kit
            | Self::Images
            | Self::Videos
            | Self::Music
            | Self::Sounds
            | Self::Speech => false,
        }
    }

    /// `on` with this one too, and what it needs.
    pub fn added_to(self, on: Features) -> Features {
        match self {
            Self::Code
            | Self::Search
            | Self::Voice
            | Self::ChatApp
            | Self::Kit
            | Self::Images
            | Self::Videos
            | Self::Music
            | Self::Sounds
            | Self::Speech => on,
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
            Self::Code
            | Self::Internet
            | Self::Search
            | Self::Voice
            | Self::ChatApp
            | Self::Kit
            | Self::Images
            | Self::Videos
            | Self::Music
            | Self::Sounds
            | Self::Speech => None,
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

/// What the instance has besides the features of the sandbox.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Setup {
    /// Where people open this Bragnan, without a final slash. Empty: not known.
    pub address: String,
    /// A web search service.
    pub search: bool,
    /// The voice service.
    pub voice: bool,
    /// The chat apps people can talk to their assistant from, by name.
    pub chat_apps: Vec<&'static str>,
    /// The environment gives the email account the server sends from; else it is in the database.
    pub outgoing: bool,
    /// The environment gives an antivirus; administrators may have chosen another, or none.
    pub antivirus: bool,
    /// The service that runs models on this server.
    pub local_models: bool,
    /// A tracking tool that is told what the requests do (ADR-0207).
    pub traces: bool,
    /// The features with a switch of their own that are on (ADR-0157).
    pub switches: bragnan_core::features::On,
}

impl Setup {
    pub fn new(cfg: &Config, chats: &bragnan_channels::Clients) -> Self {
        Self {
            address: cfg.public_url.trim_end_matches('/').to_owned(),
            search: cfg.research_sources.web.is_some(),
            voice: cfg.voice.is_some(),
            chat_apps: chats
                .all()
                .map(|c| c.channel().about())
                .filter(|a| a.two_way)
                .map(|a| a.title)
                .collect(),
            outgoing: cfg.smtp.is_some(),
            antivirus: cfg.files.clamav_addr.is_some(),
            local_models: cfg.local_models.is_some(),
            traces: cfg.traces.is_some(),
            switches: cfg.features.clone(),
        }
    }
}

/// What is on for the instance.
#[derive(Debug, Clone, Default)]
pub struct Here {
    pub features: Features,
    /// It has a code sandbox.
    pub sandbox: bool,
    pub setup: Setup,
}

/// The features whose absence changes how a request is answered, for the instructions: those of the
/// sandbox (the sandbox itself first: without it, no other matters) and the web search. What else is
/// not set up is told by `about_bragnan` when it is asked.
pub fn off(here: &Here) -> Vec<Feature> {
    let sandbox: &[Feature] = if here.sandbox {
        &[
            Feature::Internet,
            Feature::Browser,
            Feature::AppBuilds,
            Feature::Workshop,
        ]
    } else {
        &[Feature::Code]
    };
    sandbox
        .iter()
        .copied()
        .chain([Feature::Search])
        .filter(|f| !f.is_on(here))
        .collect()
}

/// A request to the administrators.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = FeatureRequest)]
pub struct Request {
    pub id: Uuid,
    pub user_id: Uuid,
    pub user_name: String,
    #[schema(value_type = Feature)]
    pub feature: String,
    /// What it is for.
    pub note: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// The open requests: the person's own, and everyone's for an administrator. Oldest first.
pub async fn pending(tx: &mut Tx) -> Result<Vec<Request>, Error> {
    sqlx::query_as(
        "SELECT id, user_id, user_name, target AS feature, note, created_at FROM proposals
          WHERE kind = 'feature' AND status = 'asked' ORDER BY created_at, id",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// When the person already asked for `feature` and nobody answered.
pub async fn asked_at(tx: &mut Tx, feature: Feature) -> Result<Option<OffsetDateTime>, Error> {
    sqlx::query_scalar(
        "SELECT created_at FROM proposals
          WHERE user_id = app_user() AND kind = 'feature' AND target = $1 AND status = 'asked'",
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
        "INSERT INTO proposals (id, tenant_id, user_id, user_name, kind, target, capability, note, status)
         VALUES ($1, $2, $3, COALESCE((SELECT left(display_name, 200) FROM users WHERE id = app_user()), ''),
                 'feature', $4, $6, $5, 'asked')
         ON CONFLICT (tenant_id, user_id, kind, target) WHERE status IN ('open', 'asked') DO NOTHING
         RETURNING user_name",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(feature.as_str())
    .bind(&note)
    .bind(feature.capability().as_str())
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

    for (admin, locale) in
        bragnan_db::who_can(db.system(), feature.capability(), Some(scope.tenant_id)).await?
    {
        let t = text::texts(&locale);
        let what = [("name", name.as_str()), ("feature", feature.name(&locale))];
        let n = New {
            user_id: admin,
            kind: "instance.feature_request",
            title: text::fill(t.feature_request_title, &what),
            body: Some(if note.is_empty() {
                t.setting_request_body.to_owned()
            } else {
                format!("{note}\n\n{}", t.setting_request_body)
            }),
            subject: json!({ "kind": "proposal", "id": id }),
            priority: Priority::Normal,
            group_key: Some("instance.feature_request".into()),
            dedup_key: Some(format!("instance.feature_request:{id}")),
        };
        notify_system(db.system(), n).await?;
    }
    Ok(true)
}

/// Declines the open requests for `feature` and tells who asked. Only for who may set it up: the
/// database lets nobody else see or change them.
pub async fn decline(db: &Db, scope: Scope, feature: Feature) -> Result<(), Error> {
    answer(db, scope, feature, false).await
}

/// Says that what was asked for is there, once an administrator set it up.
pub async fn done(db: &Db, scope: Scope, feature: Feature) -> Result<(), Error> {
    answer(db, scope, feature, true).await
}

async fn answer(db: &Db, scope: Scope, feature: Feature, on: bool) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    if !bragnan_db::can(&mut tx, feature.capability()).await? {
        return Err(Error::new(
            ErrorKind::Forbidden,
            "Only instance administrators can do this.",
        ));
    }
    let asked: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "UPDATE proposals SET status = $3, decided_by = $2, decided_at = now()
          WHERE kind = 'feature' AND target = $1 AND status = 'asked' RETURNING id, user_id",
    )
    .bind(feature.as_str())
    .bind(scope.user_id)
    .bind(if on { "accepted" } else { "declined" })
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
                ..AuditEntry::new(
                    if on {
                        "admin.sandbox.requests_accepted"
                    } else {
                        "admin.sandbox.requests_declined"
                    },
                    "success",
                )
            },
        )
        .await?;
    }
    tx.commit().await.map_err(db_err)?;
    answered(db, asked.iter().map(|(id, _)| *id)).await?;
    for (id, user) in asked {
        tell(db, id, user, feature, on).await?;
    }
    Ok(())
}

/// Closes the open requests for features that are on now, whoever turned them on and wherever, and
/// tells who asked. `by`: the administrator, when one did it just now.
pub async fn settle(db: &Db, by: Option<Scope>, here: &Here) -> Result<(), Error> {
    let now_on: Vec<&str> = Feature::ALL
        .into_iter()
        .filter(|f| f.is_on(here))
        .map(Feature::as_str)
        .collect();
    let asked: Vec<(Uuid, Uuid, String)> = sqlx::query_as(
        "UPDATE proposals SET status = 'accepted', decided_by = $2, decided_at = now()
          WHERE kind = 'feature' AND target = ANY($1) AND status = 'asked' RETURNING id, user_id, target",
    )
    .bind(&now_on)
    .bind(by.map(|s| s.user_id))
    .fetch_all(db.system())
    .await
    .map_err(db_err)?;
    answered(db, asked.iter().map(|(id, ..)| *id)).await?;
    for (id, user, feature) in asked {
        if let Some(feature) = Feature::parse(&feature) {
            tell(db, id, user, feature, true).await?;
        }
    }
    Ok(())
}

/// Whether a connected service creates what `feature` stands for. `everyone`: only those that everybody here can use.
pub async fn created(tx: &mut Tx, feature: Feature, everyone: bool) -> Result<bool, Error> {
    let Some(wanted) = feature.creates() else {
        return Ok(false);
    };
    Ok(providers::list(tx).await?.iter().any(|row| {
        row.enabled
            && (!everyone || row.owner_user_id.is_none())
            && media_routes::suggested(row, wanted).is_some()
    }))
}

/// The person just connected or changed a service: the cards that asked them for one are answered, and when everybody
/// can use it, whoever had asked the administrators is told.
pub async fn connected(db: &Db, by: Scope) -> Result<(), Error> {
    let mut tx = db.scoped(by).await?;
    let shares = bragnan_db::can(&mut tx, Capability::Models).await?;
    let (mut theirs, mut shared) = (Vec::new(), Vec::new());
    for f in Feature::ALL {
        if created(&mut tx, f, false).await? {
            theirs.push(f.as_str());
        }
        if shares && created(&mut tx, f, true).await? {
            shared.push(f.as_str());
        }
    }
    tx.commit().await.map_err(db_err)?;
    let done: Vec<(Uuid, Uuid, String, String)> = sqlx::query_as(
        "WITH waited AS (SELECT id, status FROM proposals
                          WHERE tenant_id = $1 AND kind = 'feature'
                            AND ((status = 'open' AND user_id = $2 AND target = ANY($3))
                              OR (status = 'asked' AND target = ANY($4))) FOR UPDATE)
         UPDATE proposals p SET status = 'accepted', decided_by = $2, decided_at = now()
           FROM waited w WHERE p.id = w.id RETURNING p.id, p.user_id, p.target, w.status",
    )
    .bind(by.tenant_id)
    .bind(by.user_id)
    .bind(&theirs)
    .bind(&shared)
    .fetch_all(db.system())
    .await
    .map_err(db_err)?;
    answered(db, done.iter().map(|(id, ..)| *id)).await?;
    for (id, user, target, was) in done {
        if let Some(feature) = Feature::parse(&target).filter(|_| was == "asked" && user != by.user_id) {
            tell(db, id, user, feature, true).await?;
        }
    }
    Ok(())
}

/// Every administrator was told of these requests: they are decided, nobody else has to look.
async fn answered(db: &Db, requests: impl Iterator<Item = Uuid>) -> Result<(), Error> {
    let told: Vec<String> = requests
        .map(|id| format!("instance.feature_request:{id}"))
        .collect();
    bragnan_notify::follow::settled_for_everyone(db.system(), &told).await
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
        sandbox.want_image(image, true, true).await?;
    }
    // Nothing else changed: the rest is settled when it does.
    let here = Here {
        features: on,
        sandbox: true,
        setup: Setup::default(),
    };
    settle(db, Some(scope), &here).await?;
    Ok(on)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_off_and_what_turning_on_brings() {
        let none = Features::default();
        let here = |features, sandbox, search| Here {
            features,
            sandbox,
            setup: Setup {
                search,
                ..Setup::default()
            },
        };
        assert_eq!(off(&here(none, false, true)), [Feature::Code]);
        assert_eq!(off(&here(none, false, false)), [Feature::Code, Feature::Search]);
        assert_eq!(off(&here(none, true, true)).len(), 4);
        let on = Feature::Browser.added_to(none);
        assert!(on.browser && on.internet && !on.workshop);
        assert_eq!(
            off(&here(on, true, true)),
            [Feature::AppBuilds, Feature::Workshop]
        );
        for f in Feature::ALL {
            assert_eq!(Feature::parse(f.as_str()), Some(f));
            assert_eq!(f.in_sandbox(), f.set_up_in().is_none(), "{f:?}");
            assert!(!f.in_sandbox() || f.is_on(&here(f.added_to(none), true, false)));
        }
    }
}

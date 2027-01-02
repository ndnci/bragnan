//! What the assistant proposes to change (ADR-0140): when something off, or set too low, keeps it from doing
//! what it was asked, it shows a card under its answer with the setting filled in. A proposal is a setting of
//! the catalogs and its values, never free text and never a key, and the assistant changes nothing with it: the
//! click of the person goes through the same checks as the screen of the setting. Someone whose role does not
//! cover it sends it to those whose role does.
//!
//! The requests for a feature that is off ([`crate::feature_requests`]) are kept in the same table.

use std::collections::{BTreeMap, HashMap};

use bragnan_core::access::Capability;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::features;
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err, sqlx};
use bragnan_notify::{New, Priority, notify_system, text};
use bragnan_settings::{Accept, Environment, Field, Kind as FieldKind, Stored, Unit, texts};
use serde::Serialize;
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::feature_requests::Feature;
use crate::settings_catalog::{self as mine, Setting, Snapshot};

/// The longest reason kept with a proposal.
pub const MAX_NOTE: usize = 500;
/// How the assistant names a part of the server: `part.voice`.
pub const PART: &str = "part.";
/// How it names a feature the person hid from their own menus: `show.tables`.
pub const SHOW: &str = "show.";
/// The parts the manager installs (`bragnan_manager::Component`, compared by a test of the API).
pub const PARTS: [&str; 8] = [
    "antivirus",
    "voice",
    "models",
    "sandbox",
    "relaynest",
    "search",
    "signal",
    "tunnels",
];
/// The only field of a setting of a person.
const VALUE: &str = "value";

/// The values proposed, by field.
pub type Wanted = BTreeMap<String, String>;

/// What a proposal is about.
#[derive(Debug, Clone, Copy)]
pub enum Thing {
    /// A feature that is off, asked for with `request_feature`.
    Feature(Feature),
    /// A setting of the instance.
    Instance(&'static Unit),
    /// A setting of the person alone.
    Personal(&'static Setting),
    /// A part of the server to install.
    Part(&'static str),
    /// A feature to put back in the person's own menus (ADR-0238): it works, and they hid its screens.
    Shown(&'static features::Feature),
}

/// The features whose screens a person may hide, so that they can be shown again.
fn hideable(id: &str) -> Option<&'static features::Feature> {
    features::get(id).filter(|f| f.menus)
}

impl Thing {
    /// By the id `find_settings` gives. A setting only its screen changes is none of them.
    pub fn named(id: &str) -> Option<Self> {
        if let Some(part) = id.strip_prefix(PART) {
            return PARTS.into_iter().find(|p| *p == part).map(Self::Part);
        }
        if let Some(id) = id.strip_prefix(SHOW) {
            return hideable(id).map(Self::Shown);
        }
        match mine::get(id) {
            Some(s) if s.kind != mine::Kind::ScreenOnly => Some(Self::Personal(s)),
            _ => bragnan_settings::catalog::unit(id).map(Self::Instance),
        }
    }

    fn kept(kind: &str, target: &str) -> Option<Self> {
        match kind {
            "feature" => Feature::parse(target).map(Self::Feature),
            "instance" => bragnan_settings::catalog::unit(target).map(Self::Instance),
            "personal" => mine::get(target).map(Self::Personal),
            "part" => PARTS.into_iter().find(|p| *p == target).map(Self::Part),
            "show" => hideable(target).map(Self::Shown),
            _ => None,
        }
    }

    pub fn kind(self) -> &'static str {
        match self {
            Self::Feature(_) => "feature",
            Self::Instance(_) => "instance",
            Self::Personal(_) => "personal",
            Self::Part(_) => "part",
            Self::Shown(_) => "show",
        }
    }

    pub fn target(self) -> &'static str {
        match self {
            Self::Feature(f) => f.as_str(),
            Self::Instance(u) => u.id,
            Self::Personal(s) => s.id,
            Self::Part(p) => p,
            Self::Shown(f) => &f.id,
        }
    }

    /// What a role must cover to accept it; none for what is the person's alone.
    pub fn capability(self) -> Option<Capability> {
        match self {
            Self::Feature(f) => Some(f.capability()),
            Self::Instance(u) => Some(u.capability()),
            Self::Personal(_) | Self::Shown(_) => None,
            Self::Part(_) => Some(Capability::Server),
        }
    }

    /// Its name for people, in their language.
    pub fn name(self, locale: &str) -> &'static str {
        match self {
            Self::Feature(f) => f.name(locale),
            Self::Instance(u) => texts::name(locale, u),
            Self::Personal(s) => texts::personal(locale, s.id).unwrap_or(s.id),
            Self::Part(p) => texts::part(locale, p).unwrap_or(p),
            Self::Shown(f) => switch_of(f).map_or(f.name.as_str(), |u| texts::name(locale, u)),
        }
    }

    /// What it is for, and in which unit it counts, in the person's language.
    pub fn about(self, locale: &str) -> Option<String> {
        match self {
            Self::Instance(u) => texts::purpose(locale, u.id).map(str::to_owned),
            Self::Part(p) => texts::purpose(locale, &format!("{PART}{p}")).map(str::to_owned),
            Self::Feature(f) => {
                let services = f.services().join(", ");
                (!services.is_empty())
                    .then(|| text::fill(text::texts(locale).feature_services, &[("services", &services)]))
            }
            Self::Shown(f) => switch_of(f)
                .and_then(|u| texts::purpose(locale, u.id))
                .map(str::to_owned),
            Self::Personal(_) => None,
        }
    }

    /// The section of the app that shows it.
    pub fn section(self) -> &'static str {
        match self {
            Self::Feature(f) => f.set_up_in().map_or("instance", |(section, _)| section),
            Self::Instance(u) => crate::tools::instance_settings::section(u),
            Self::Personal(s) => s.section,
            Self::Part("models") => "localModels",
            Self::Part(_) => "server",
            Self::Shown(_) => "offered",
        }
    }

    /// Checks what the assistant proposes, as the screen would. An error is for the assistant.
    pub fn check(self, values: &serde_json::Map<String, Value>) -> Result<Wanted, Error> {
        let bad = |why: String| Error::new(ErrorKind::Validation, why);
        match self {
            Self::Feature(_) | Self::Part(_) | Self::Shown(_) if values.is_empty() => Ok(Wanted::new()),
            Self::Feature(_) | Self::Part(_) | Self::Shown(_) => Err(bad("This takes no values.".into())),
            Self::Personal(s) => {
                let value = values
                    .get(VALUE)
                    .filter(|_| values.len() == 1)
                    .ok_or_else(|| bad(format!("Give {} one field: `{VALUE}`.", s.id)))?;
                let value = mine::parse(s, value)?;
                Ok(Wanted::from([(VALUE.to_owned(), written(&value))]))
            }
            Self::Instance(unit) => {
                let typed = values
                    .iter()
                    .map(|(name, value)| {
                        let field = unit.field(name).ok_or_else(|| Error::field(name, "unknown"))?;
                        Ok((name.clone(), crate::tools::instance_settings::typed(field, value)))
                    })
                    .collect::<Result<_, Error>>();
                typed
                    .and_then(|typed| bragnan_settings::proposed(unit, &typed))
                    .map_err(|e| {
                        let about = e.fields.first().map_or("", |f| f.code.as_str());
                        if about == "secret" {
                            return bad(
                                "Never propose a key: the person types it on the screen. Leave it out."
                                    .into(),
                            );
                        }
                        let fields: Vec<String> = unit
                            .fields
                            .iter()
                            .filter(|f| f.kind != FieldKind::Secret)
                            .map(|f| {
                                format!(
                                    "{} accepts {}",
                                    f.name,
                                    crate::tools::instance_settings::accepts(f)
                                )
                            })
                            .collect();
                        bad(format!("These values are not accepted. {}.", fields.join("; ")))
                    })
            }
        }
    }
}

/// The setting that turns a feature on, which has its words in every language.
fn switch_of(f: &features::Feature) -> Option<&'static Unit> {
    bragnan_settings::catalog::unit(&f.setting()?)
}

/// A value as it is kept and compared.
fn written(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        // 1.2 read back from the database is 1.2000000476837158.
        Value::Number(n) => n
            .as_f64()
            .map_or_else(|| n.to_string(), |n| ((n * 100.0).round() / 100.0).to_string()),
        other => other.to_string(),
    }
}

/// One field a proposal changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[schema(as = ProposedChange)]
pub struct Change {
    /// The field, when the setting has several.
    pub name: Option<String>,
    /// What it is now; `null` when it is empty, or not the person's to know.
    pub before: Option<String>,
    pub after: Option<String>,
    /// The values are `true` and `false`, for the app to say in its own words.
    pub toggle: bool,
}

/// What a setting of the instance would become, for someone who may not know what it is now.
pub fn asked_changes(unit: &'static Unit, wanted: &Wanted, locale: &str) -> Vec<Change> {
    unit.fields
        .iter()
        .filter_map(|f| {
            let will = wanted.get(f.name)?;
            Some(Change {
                name: texts::field(locale, unit, f).map(str::to_owned),
                before: None,
                after: Some(texts::value(locale, unit, f, will)),
                toggle: f.kind == FieldKind::Toggle,
            })
        })
        .collect()
}

/// What a field becomes. A list keeps what it has: who proposes may not know what is in it.
fn becomes(env: &Environment, unit: &Unit, f: &Field, stored: &Stored, will: &str) -> String {
    if f.kind != FieldKind::List {
        return will.to_owned();
    }
    let now = env.value(unit, f, stored).unwrap_or_default();
    let mut all: Vec<&str> = now.split(',').filter(|e| !e.is_empty()).collect();
    for entry in will.split(',') {
        if !all.contains(&entry) {
            all.push(entry);
        }
    }
    all.join(",")
}

/// The setting with what is proposed, as its form would send it: the rest stays as it is, and a key that is
/// not sent is kept.
pub fn filled(
    env: &Environment,
    unit: &'static Unit,
    stored: &Stored,
    wanted: &Wanted,
) -> HashMap<String, Option<String>> {
    unit.fields
        .iter()
        .filter(|f| f.kind != FieldKind::Secret)
        .map(|f| {
            let value = match wanted.get(f.name) {
                Some(will) => Some(becomes(env, unit, f, stored, will)),
                None => stored.value(unit.id, f.name).map(str::to_owned),
            };
            (f.name.to_owned(), value)
        })
        .collect()
}

/// Whether accepting would be refused: the check made when it is saved, made before it is shown. Only for
/// what a click applies: a form still lacks its key.
pub fn fits(env: &Environment, unit: &'static Unit, stored: &Stored, wanted: &Wanted) -> Result<(), Error> {
    if !matches!(unit.accept(), Accept::Apply | Accept::Password) {
        return Ok(());
    }
    let values = bragnan_settings::read(env, unit, &filled(env, unit, stored, wanted), stored)?;
    env.checked(&stored.with(unit, Some(values)), unit)?;
    Ok(())
}

/// What accepting would change in a setting of the instance.
pub fn changes(
    env: &Environment,
    unit: &'static Unit,
    stored: &Stored,
    wanted: &Wanted,
    locale: &str,
) -> Vec<Change> {
    let shown = |f, v: String| texts::value(locale, unit, f, &v);
    unit.fields
        .iter()
        .filter_map(|f| {
            let will = becomes(env, unit, f, stored, wanted.get(f.name)?);
            let was = env.value(unit, f, stored);
            (was.as_ref() != Some(&will)).then(|| Change {
                name: texts::field(locale, unit, f).map(str::to_owned),
                before: was.map(|v| shown(f, v)),
                after: Some(shown(f, will)),
                toggle: f.kind == FieldKind::Toggle,
            })
        })
        .collect()
}

/// The same for a setting of the person.
pub fn my_changes(setting: &Setting, now: &Snapshot, wanted: &Wanted, locale: &str) -> Vec<Change> {
    let Some(will) = wanted.get(VALUE) else {
        return Vec::new();
    };
    let was = now
        .value(setting.id)
        .filter(|v| !v.is_null())
        .map(|v| written(&v));
    if was.as_ref() == Some(will) {
        return Vec::new();
    }
    let shown = |v: &String| texts::personal_value(locale, setting.id, v);
    vec![Change {
        name: None,
        before: was.as_ref().map(shown),
        after: Some(shown(will)),
        toggle: setting.kind == mine::Kind::Toggle,
    }]
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Proposal {
    pub id: Uuid,
    pub user_id: Uuid,
    pub user_name: String,
    pub run_id: Option<Uuid>,
    kind: String,
    target: String,
    pub wanted: sqlx::types::Json<Wanted>,
    pub note: String,
    pub outside: bool,
    /// `open`, `asked`, `accepted`, `declined` or `replaced`.
    pub status: String,
    pub created_at: OffsetDateTime,
    pub decided_at: Option<OffsetDateTime>,
}

const COLUMNS: &str =
    "id, user_id, user_name, run_id, kind, target, wanted, note, outside, status, created_at, decided_at";

impl Proposal {
    /// None once a version of Bragnan no longer has it.
    pub fn thing(&self) -> Option<Thing> {
        Thing::kept(&self.kind, &self.target)
    }

    /// Nobody answered yet.
    pub fn waits(&self) -> bool {
        matches!(self.status.as_str(), "open" | "asked")
    }

    /// The value proposed for a setting of the person.
    pub fn value(&self) -> Option<Value> {
        self.wanted.get(VALUE).map(|v| json!(v))
    }
}

/// Keeps a proposal, in the place of another one for the same thing. `None`: the person already sent one to
/// the administrators, who have not answered.
pub async fn propose(
    db: &Db,
    scope: Scope,
    // None: the person asks for it on a screen.
    run_id: Option<Uuid>,
    thing: Thing,
    wanted: &Wanted,
    note: &str,
    outside: bool,
) -> Result<Option<Uuid>, Error> {
    let note: String = note.trim().chars().take(MAX_NOTE).collect();
    let id = Uuid::now_v7();
    let mut tx = db.scoped(scope).await?;
    // What is on screen never changes under a click: other values are another proposal.
    sqlx::query(
        "UPDATE proposals SET status = 'replaced', decided_at = now()
          WHERE user_id = app_user() AND kind = $1 AND target = $2 AND status = 'open'",
    )
    .bind(thing.kind())
    .bind(thing.target())
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    let made = sqlx::query(
        "INSERT INTO proposals (id, tenant_id, user_id, user_name, run_id, kind, target, capability, wanted, note, outside)
         VALUES ($1, $2, $3, COALESCE((SELECT left(display_name, 200) FROM users WHERE id = app_user()), ''),
                 $4, $5, $6, $7, $8, $9, $10)
         ON CONFLICT (tenant_id, user_id, kind, target) WHERE status IN ('open', 'asked') DO NOTHING",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(run_id)
    .bind(thing.kind())
    .bind(thing.target())
    .bind(thing.capability().map(Capability::as_str))
    .bind(sqlx::types::Json(wanted))
    .bind(&note)
    .bind(outside)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    tx.commit().await.map_err(db_err)?;
    Ok((made > 0).then_some(id))
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<Option<Proposal>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM proposals WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

/// What people asked and the role of the person covers, the oldest first.
pub async fn asked(tx: &mut Tx) -> Result<Vec<Proposal>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM proposals
          WHERE status = 'asked' AND capability IS NOT NULL AND app_can(capability)
          ORDER BY created_at, id LIMIT 100"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// What the person sent and nobody answered, by kind and target, with when.
pub async fn sent(tx: &mut Tx) -> Result<HashMap<(String, String), OffsetDateTime>, Error> {
    let rows: Vec<(String, String, OffsetDateTime)> = sqlx::query_as(
        "SELECT kind, target, created_at FROM proposals WHERE user_id = app_user() AND status = 'asked'",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(rows.into_iter().map(|(k, t, at)| ((k, t), at)).collect())
}

/// How many wait for the person.
pub async fn count(tx: &mut Tx) -> Result<i64, Error> {
    sqlx::query_scalar(
        "SELECT count(*) FROM proposals
          WHERE status = 'asked' AND capability IS NOT NULL AND app_can(capability)",
    )
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

fn answered() -> Error {
    Error::new(ErrorKind::Conflict, "This was already answered.")
}

/// Sends a proposal to those whose role covers it, and notifies them.
pub async fn ask(db: &Db, scope: Scope, p: &Proposal) -> Result<(), Error> {
    let thing = p.thing().ok_or_else(Error::not_found)?;
    let Some(capability) = thing.capability() else {
        return Err(Error::new(
            ErrorKind::Conflict,
            "This is the person's own setting: nobody else decides it.",
        ));
    };
    let mut tx = db.scoped(scope).await?;
    let sent = sqlx::query(
        "UPDATE proposals SET status = 'asked' WHERE id = $1 AND user_id = app_user() AND status = 'open'",
    )
    .bind(p.id)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    if sent == 0 {
        return Err(answered());
    }
    record(&mut tx, scope, "proposal.asked", thing, json!({})).await?;
    tx.commit().await.map_err(db_err)?;
    for (admin, locale) in bragnan_db::who_can(db.system(), capability, Some(scope.tenant_id)).await? {
        let t = text::texts(&locale);
        let what = [("name", p.user_name.as_str()), ("setting", thing.name(&locale))];
        let n = New {
            user_id: admin,
            kind: "instance.setting_request",
            title: text::fill(t.setting_request_title, &what),
            body: Some(if p.note.is_empty() {
                t.setting_request_body.to_owned()
            } else {
                format!("{}\n\n{}", p.note, t.setting_request_body)
            }),
            subject: json!({ "kind": "proposal", "id": p.id }),
            priority: Priority::Normal,
            group_key: Some("instance.setting_request".into()),
            dedup_key: Some(format!("instance.setting_request:{}", p.id)),
        };
        notify_system(db.system(), n).await?;
    }
    Ok(())
}

async fn record(
    tx: &mut Tx,
    scope: Scope,
    action: &'static str,
    thing: Thing,
    metadata: Value,
) -> Result<(), Error> {
    let entry = AuditEntry {
        tenant_id: Some(scope.tenant_id),
        actor_type: "user",
        actor_id: Some(scope.user_id),
        target_type: Some("setting"),
        target_id: Some(format!("{}.{}", thing.kind(), thing.target())),
        metadata,
        ..AuditEntry::new(action, "success")
    };
    audit(tx, entry).await
}

/// Closes a proposal with the answer of the person, whose click already did what it says, and tells who
/// asked for it. The database refuses an answer their role does not cover.
pub async fn decide(db: &Db, scope: Scope, p: &Proposal, accept: bool) -> Result<(), Error> {
    let thing = p.thing().ok_or_else(Error::not_found)?;
    let mut tx = db.scoped(scope).await?;
    let done = sqlx::query(
        "UPDATE proposals SET status = $2, decided_by = $3, decided_at = now()
          WHERE id = $1 AND status IN ('open', 'asked')",
    )
    .bind(p.id)
    .bind(if accept { "accepted" } else { "declined" })
    .bind(scope.user_id)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    if done == 0 {
        return Err(answered());
    }
    let action = if accept {
        "proposal.accepted"
    } else {
        "proposal.declined"
    };
    record(&mut tx, scope, action, thing, json!({ "asked_by": p.user_id })).await?;
    tx.commit().await.map_err(db_err)?;
    nobody_waits(db, &[p.id]).await?;
    // One's own answer is on the screen.
    if p.status == "asked" && p.user_id != scope.user_id {
        tell(db, p.id, p.user_id, p.run_id, thing, accept).await?;
    }
    Ok(())
}

/// A setting of the instance was just saved, on its screen or by a proposal: what was proposed for it is
/// answered, and those who had asked for it are told.
pub async fn settled(db: &Db, by: Scope, unit: &'static Unit) -> Result<(), Error> {
    let done: Vec<(Uuid, Uuid, Option<Uuid>, String)> = sqlx::query_as(
        "WITH waited AS (SELECT id, status FROM proposals
                          WHERE tenant_id = $1 AND kind = 'instance' AND target = $2
                            AND (status = 'asked' OR (status = 'open' AND user_id = $3)) FOR UPDATE)
         UPDATE proposals p SET status = 'accepted', decided_by = $3, decided_at = now()
           FROM waited w WHERE p.id = w.id RETURNING p.id, p.user_id, p.run_id, w.status",
    )
    .bind(by.tenant_id)
    .bind(unit.id)
    .bind(by.user_id)
    .fetch_all(db.system())
    .await
    .map_err(db_err)?;
    nobody_waits(db, &done.iter().map(|(id, ..)| *id).collect::<Vec<_>>()).await?;
    for (id, user, run, was) in done {
        if was == "asked" && user != by.user_id {
            tell(db, id, user, run, Thing::Instance(unit), true).await?;
        }
    }
    Ok(())
}

/// These are decided: everyone who was asked has nothing left to answer.
async fn nobody_waits(db: &Db, decided: &[Uuid]) -> Result<(), Error> {
    let told: Vec<String> = decided
        .iter()
        .map(|id| format!("instance.setting_request:{id}"))
        .collect();
    bragnan_notify::follow::settled_for_everyone(db.system(), &told).await
}

/// Tells the person who asked what the administrators decided. It opens their request, where they can ask it
/// again.
async fn tell(
    db: &Db,
    id: Uuid,
    user: Uuid,
    run: Option<Uuid>,
    thing: Thing,
    accepted: bool,
) -> Result<(), Error> {
    let locale: Option<String> = sqlx::query_scalar("SELECT locale FROM users WHERE id = $1")
        .bind(user)
        .fetch_optional(db.system())
        .await
        .map_err(db_err)?;
    let locale = locale.unwrap_or_else(|| "en".into());
    let t = text::texts(&locale);
    let (title, body) = match (accepted, thing) {
        (true, Thing::Part(_)) => (t.part_on_title, t.part_on_body),
        (true, _) => (t.setting_on_title, t.setting_on_body),
        (false, _) => (t.setting_declined_title, t.feature_declined_body),
    };
    let n = New {
        user_id: user,
        kind: "instance.setting_settled",
        title: text::fill(title, &[("setting", thing.name(&locale))]),
        body: Some(body.to_owned()),
        subject: run.map_or_else(|| json!({}), |run| json!({ "kind": "run", "id": run })),
        priority: Priority::Normal,
        group_key: None,
        dedup_key: Some(format!("instance.setting_settled:{id}")),
    };
    notify_system(db.system(), n).await?;
    Ok(())
}

/// Whether accepting it is a click, a password or its screen; `Never` is not proposed at all.
pub fn accept(thing: Thing) -> Accept {
    match thing {
        Thing::Instance(unit) => unit.accept(),
        Thing::Part(_) => Accept::Password,
        Thing::Personal(_) | Thing::Feature(_) | Thing::Shown(_) => Accept::Apply,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn values(v: Value) -> serde_json::Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn what_a_person_may_hide_can_be_shown_again() {
        for f in features::all() {
            let id = format!("{SHOW}{}", f.id);
            assert_eq!(Thing::named(&id).is_some(), f.menus, "{id}");
            let Some(thing) = Thing::named(&id) else { continue };
            assert_eq!(Thing::kept(thing.kind(), thing.target()).unwrap().target(), f.id);
            assert!(thing.capability().is_none() && thing.check(&values(json!({}))).is_ok());
            assert!(thing.check(&values(json!({ "value": "on" }))).is_err());
            for locale in bragnan_core::locale::codes() {
                assert!(
                    !thing.name(locale).is_empty() && thing.about(locale).is_some(),
                    "{id} in {locale}"
                );
            }
        }
        assert!(Thing::named("show.another").is_none());
    }

    #[test]
    fn a_name_means_one_thing_and_everything_has_a_name_in_every_language() {
        for s in mine::CATALOG.iter().filter(|s| s.kind != mine::Kind::ScreenOnly) {
            assert!(bragnan_settings::catalog::unit(s.id).is_none(), "{} twice", s.id);
            for locale in bragnan_core::locale::codes() {
                assert!(texts::personal(locale, s.id).is_some(), "{} in {locale}", s.id);
            }
        }
        for part in PARTS {
            assert!(matches!(
                Thing::named(&format!("{PART}{part}")),
                Some(Thing::Part(_))
            ));
            for locale in bragnan_core::locale::codes() {
                assert!(texts::part(locale, part).is_some(), "{part} in {locale}");
            }
        }
        // Only its screen changes it: nothing to propose.
        assert!(Thing::named("kill_switch").is_none());
        assert!(Thing::named("part.root").is_none());
    }

    #[test]
    fn only_what_the_screen_accepts_is_proposed_and_never_a_key() {
        let unit = |id| Thing::named(id).unwrap();
        let wanted = unit("max_upload")
            .check(&values(json!({ "value": 1024 })))
            .unwrap();
        assert_eq!(wanted["value"], "1024");
        assert!(unit("max_upload").check(&values(json!({ "value": 0 }))).is_err());
        assert!(unit("max_upload").check(&values(json!({ "other": 1 }))).is_err());
        // The service is chosen, its key is typed by the person.
        let search = unit("web_search");
        assert!(search.check(&values(json!({ "service": "brave" }))).is_ok());
        let key = unit("telegram")
            .check(&values(json!({ "bot_token": "1:x" })))
            .unwrap_err();
        assert!(key.message.contains("Never propose a key"), "{}", key.message);
        let push = unit("notifications.push")
            .check(&values(json!({ "value": true })))
            .unwrap();
        assert_eq!(push["value"], "true");
        assert!(unit("part.voice").check(&values(json!({}))).unwrap().is_empty());
        assert!(
            unit("part.voice")
                .check(&values(json!({ "version": "1" })))
                .is_err()
        );
    }
}

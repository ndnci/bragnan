//! The ways out in the database. Row-level security says who sees and changes which: those of the instance are
//! seen by everyone, and changed by who manages the server; a member's own are theirs alone.

use std::collections::BTreeMap;
use std::sync::{Arc, PoisonError, RwLock};

use bragnan_core::error::{Error, ErrorKind, FieldError};
use bragnan_db::{AuditEntry, Scope, Tx, audit, db_err, sqlx};
use bragnan_net::Policy;
use bragnan_net::way_out::{self, Failure, Out, Sites};
use bragnan_tunnels::client::{Closed, Tunnels};
use bragnan_tunnels::wireguard;
use bragnan_vault::{Envelope, Sealed};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{Kind, MAX_SECRET, MAX_SITES, MAX_WAYS, OnFailure, Rule, SECRET_PURPOSE, Use, services, site};

/// The uses that do not follow the rule of their way out, by their word.
pub type OwnRules = BTreeMap<String, Rule>;

/// A way out as the screens show it: never its secret.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct WayOut {
    pub id: Uuid,
    /// Of the instance: it serves everyone. Otherwise the caller's own.
    pub instance: bool,
    pub label: String,
    /// What was chosen in the list, for its name and its guide.
    pub service: String,
    pub kind: Kind,
    /// Of a proxy.
    #[schema(required = true)]
    pub host: Option<String>,
    #[schema(required = true)]
    pub port: Option<u16>,
    #[schema(required = true)]
    pub username: Option<String>,
    /// The device the traffic goes out by, with Tailscale.
    #[schema(required = true)]
    pub exit_node: Option<String>,
    pub has_secret: bool,
    pub uses: Vec<Use>,
    pub rule: Rule,
    /// The uses that have a rule of their own.
    #[schema(value_type = std::collections::HashMap<String, Rule>)]
    pub own_rules: OwnRules,
    pub sites: Vec<String>,
    pub on_failure: OnFailure,
    pub enabled: bool,
    /// `unchecked`, `ok`, `same_address` (sites still see the server's), or why nothing came through:
    /// `unreachable`, `login`, `site`, `address`, `protocol`.
    pub status: String,
    /// The address and the country sites see, at the last check.
    #[schema(required = true)]
    pub seen_address: Option<String>,
    #[schema(required = true)]
    pub seen_country: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(required = true)]
    pub checked_at: Option<OffsetDateTime>,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    tenant_id: Uuid,
    user_id: Option<Uuid>,
    label: String,
    service: String,
    kind: String,
    config: Value,
    key_version: Option<i32>,
    wrapped_dek: Option<Vec<u8>>,
    ciphertext: Option<Vec<u8>>,
    uses: Vec<String>,
    rule: String,
    own_rules: sqlx::types::Json<OwnRules>,
    sites: Vec<String>,
    on_failure: String,
    enabled: bool,
    status: String,
    seen_address: Option<String>,
    seen_country: Option<String>,
    checked_at: Option<OffsetDateTime>,
}

const SELECT: &str = "SELECT id, tenant_id, user_id, label, service, kind, config, key_version, wrapped_dek,
        ciphertext, uses, rule, own_rules, sites, on_failure, enabled, status, seen_address, seen_country, checked_at
     FROM ways_out";

impl Row {
    fn text(&self, key: &str) -> Option<String> {
        self.config[key].as_str().map(str::to_owned)
    }

    fn port(&self) -> Option<u16> {
        self.config["port"].as_u64().and_then(|p| u16::try_from(p).ok())
    }

    fn shown(self) -> Option<WayOut> {
        Some(WayOut {
            id: self.id,
            instance: self.user_id.is_none(),
            kind: Kind::parse(&self.kind)?,
            host: self.text("host"),
            port: self.port(),
            username: self.text("username"),
            exit_node: self.text("exit_node"),
            has_secret: self.ciphertext.is_some(),
            uses: self.uses.iter().filter_map(|u| Use::parse(u)).collect(),
            rule: Rule::parse(&self.rule)?,
            own_rules: self.own_rules.0,
            on_failure: OnFailure::parse(&self.on_failure)?,
            label: self.label,
            service: self.service,
            sites: self.sites,
            enabled: self.enabled,
            status: self.status,
            seen_address: self.seen_address,
            seen_country: self.seen_country,
            checked_at: self.checked_at,
        })
    }

    fn secret(&self, env: &Envelope) -> Result<Option<Zeroizing<String>>, Error> {
        let (Some(v), Some(dek), Some(ct)) = (self.key_version, &self.wrapped_dek, &self.ciphertext) else {
            return Ok(None);
        };
        let sealed = Sealed {
            key_version: v as u32,
            wrapped_dek: dek.clone(),
            ciphertext: ct.clone(),
        };
        let plain = env.open(self.tenant_id, self.id, SECRET_PURPOSE, &sealed)?;
        String::from_utf8(plain.to_vec())
            .map(|s| Some(Zeroizing::new(s)))
            .map_err(|_| Error::new(ErrorKind::Internal, "the secret of a way out is unreadable"))
    }

    fn by(&self, env: &Envelope) -> Result<Option<By>, Error> {
        let tunnel = match Kind::parse(&self.kind) {
            Some(Kind::Wireguard) => bragnan_tunnels::Kind::Wireguard,
            Some(Kind::Tailscale) => bragnan_tunnels::Kind::Tailscale,
            _ => return Ok(self.proxy(env)?.map(By::Proxy)),
        };
        Ok(self.secret(env)?.map(|s| {
            By::Tunnel(bragnan_tunnels::Ask {
                kind: tunnel,
                secret: s.to_string(),
                exit_node: self.text("exit_node"),
            })
        }))
    }

    /// The proxy itself, for the kinds that are one.
    fn proxy(&self, env: &Envelope) -> Result<Option<way_out::WayOut>, Error> {
        let kind = match Kind::parse(&self.kind) {
            Some(Kind::Http) => way_out::Kind::Http,
            Some(Kind::Socks5) => way_out::Kind::Socks5,
            _ => return Ok(None),
        };
        let login = match self.text("username") {
            Some(name) => Some((name, self.secret(env)?.map(|s| s.to_string()).unwrap_or_default())),
            None => None,
        };
        let host = self.text("host").unwrap_or_default();
        way_out::WayOut::new(
            kind,
            &host,
            self.port().unwrap_or_default(),
            login,
            Policy::PublicOnly,
        )
        .map(Some)
        .map_err(|_| Error::new(ErrorKind::Internal, "a way out is written wrong"))
    }
}

/// The caller's own, then those of the instance.
pub async fn list(tx: &mut Tx) -> Result<Vec<WayOut>, Error> {
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SELECT} ORDER BY (user_id IS NULL), created_at"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(rows.into_iter().filter_map(Row::shown).collect())
}

async fn row(tx: &mut Tx, id: Uuid) -> Result<Row, Error> {
    let row: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!("{SELECT} WHERE id = $1")))
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?;
    row.ok_or_else(Error::not_found)
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<WayOut, Error> {
    row(tx, id).await?.shown().ok_or_else(Error::not_found)
}

fn all_enabled() -> bool {
    true
}

fn stop() -> OnFailure {
    OnFailure::Stop
}

#[derive(Clone, Deserialize, utoipa::ToSchema)]
#[schema(as = NewWayOut)]
pub struct New {
    /// For everyone: asks for the right to manage the server.
    #[serde(default)]
    pub instance: bool,
    pub label: String,
    pub service: String,
    pub kind: Kind,
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub exit_node: Option<String>,
    /// The password of a proxy, the WireGuard file, or the key of Tailscale.
    #[serde(default)]
    pub secret: Option<String>,
    pub uses: Vec<Use>,
    pub rule: Rule,
    /// The uses that have a rule of their own: `{"models": "always"}`.
    #[serde(default)]
    #[schema(value_type = std::collections::HashMap<String, Rule>)]
    pub own_rules: OwnRules,
    #[serde(default)]
    pub sites: Vec<String>,
    #[serde(default = "stop")]
    pub on_failure: OnFailure,
    #[serde(default = "all_enabled")]
    pub enabled: bool,
}

/// What is given is changed. A new secret takes the place of the one kept; without one, that one stays.
#[derive(Clone, Default, Deserialize, utoipa::ToSchema)]
#[schema(as = WayOutChanges)]
pub struct Changes {
    pub label: Option<String>,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub username: Option<String>,
    pub exit_node: Option<String>,
    pub secret: Option<String>,
    pub uses: Option<Vec<Use>>,
    pub rule: Option<Rule>,
    #[schema(value_type = Option<std::collections::HashMap<String, Rule>>)]
    pub own_rules: Option<OwnRules>,
    pub sites: Option<Vec<String>>,
    pub on_failure: Option<OnFailure>,
    pub enabled: Option<bool>,
}

fn given(s: Option<String>) -> Option<String> {
    s.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

/// What is written is checked as a whole, whether it is new or changed; returns the sites as they are kept.
fn check(n: &New, has_secret: bool) -> Result<Vec<String>, Error> {
    let mut wrong = Vec::new();
    let mut say = |field: &str, ok: bool, code: &str| {
        if !ok && !wrong.iter().any(|f: &FieldError| f.field == field) {
            wrong.push(FieldError {
                field: field.into(),
                code: code.into(),
            });
        }
    };
    say(
        "label",
        (1..=80).contains(&n.label.trim().chars().count()),
        "length",
    );
    say("service", services::gives(&n.service, n.kind), "invalid");
    let secret = n.secret.as_deref().unwrap_or_default();
    say("secret", secret.len() <= MAX_SECRET, "length");
    match n.kind {
        Kind::Http | Kind::Socks5 => {
            say("host", n.host.is_some(), "required");
            say("port", n.port.is_some_and(|p| p > 0), "required");
            let login = n.username.clone().map(|name| (name, secret.to_owned()));
            say("username", login.is_some() || secret.is_empty(), "required");
            if let (Some(host), Some(port)) = (&n.host, n.port.filter(|p| *p > 0)) {
                let kind = way_out::Kind::Http;
                let made = |login| way_out::WayOut::new(kind, host, port, login, Policy::PublicOnly).is_ok();
                say("host", made(None), "invalid");
                say("username", made(login) || !made(None), "invalid");
            }
        }
        Kind::Wireguard => {
            say("secret", has_secret || !secret.is_empty(), "required");
            if let Some(Err(e)) = (!secret.is_empty()).then(|| wireguard::read(secret)) {
                say("secret", false, e.as_str());
            }
        }
        Kind::Tailscale => {
            say("secret", has_secret || !secret.is_empty(), "required");
            // An address of their network: the check gives the devices to choose from.
            let device = n.exit_node.as_deref().map(str::parse::<std::net::Ipv4Addr>);
            say("exit_node", !matches!(device, Some(Err(_))), "invalid");
        }
    }
    say("uses", !n.uses.is_empty(), "required");
    let mut sites: Vec<String> = Vec::new();
    for raw in &n.sites {
        match site(raw) {
            Some(s) if !sites.contains(&s) => sites.push(s),
            Some(_) => {}
            None => say("sites", false, "invalid"),
        }
    }
    say("sites", sites.len() <= MAX_SITES, "too_many");
    // One kept of a use that is no longer chosen says nothing, and comes back with it.
    say(
        "own_rules",
        n.own_rules.keys().all(|u| Use::parse(u).is_some()),
        "invalid",
    );
    let named = n.rule == Rule::Sites
        || n.uses
            .iter()
            .any(|u| n.own_rules.get(u.as_str()) == Some(&Rule::Sites));
    say("sites", !named || !sites.is_empty(), "required");
    if wrong.is_empty() {
        Ok(sites)
    } else {
        Err(Error::validation(wrong))
    }
}

fn config(n: &New) -> Value {
    match n.kind {
        Kind::Http | Kind::Socks5 => json!({ "host": n.host, "port": n.port, "username": n.username }),
        Kind::Wireguard => json!({}),
        Kind::Tailscale => json!({ "exit_node": n.exit_node }),
    }
}

async fn write(tx: &mut Tx, scope: Scope, id: Uuid, action: &str, n: &New) -> Result<(), Error> {
    audit(
        tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("way_out"),
            target_id: Some(id.to_string()),
            metadata: json!({ "kind": n.kind.as_str(), "service": n.service, "instance": n.instance }),
            ..AuditEntry::new(action, "success")
        },
    )
    .await
}

pub async fn create(tx: &mut Tx, env: &Envelope, scope: Scope, mut n: New) -> Result<WayOut, Error> {
    (n.host, n.username, n.exit_node) = (given(n.host), given(n.username), given(n.exit_node));
    let sites = check(&n, false)?;
    let id = Uuid::now_v7();
    let owner = (!n.instance).then_some(scope.user_id);
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ways_out WHERE user_id IS NOT DISTINCT FROM $1")
            .bind(owner)
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?;
    if count >= MAX_WAYS {
        return Err(Error::field("label", "too_many"));
    }
    let sealed = match n.secret.as_deref().filter(|s| !s.is_empty()) {
        Some(s) => Some(env.seal(scope.tenant_id, id, SECRET_PURPOSE, s.as_bytes())?),
        None => None,
    };
    sqlx::query(
        "INSERT INTO ways_out (id, tenant_id, user_id, label, service, kind, config, key_version, wrapped_dek,
                               ciphertext, uses, rule, sites, enabled, own_rules, on_failure)
         VALUES ($1, app_tenant(), $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15)",
    )
    .bind(id)
    .bind(owner)
    .bind(n.label.trim())
    .bind(&n.service)
    .bind(n.kind.as_str())
    .bind(config(&n))
    .bind(sealed.as_ref().map(|s| s.key_version as i32))
    .bind(sealed.as_ref().map(|s| s.wrapped_dek.clone()))
    .bind(sealed.as_ref().map(|s| s.ciphertext.clone()))
    .bind(n.uses.iter().map(|u| u.as_str()).collect::<Vec<_>>())
    .bind(n.rule.as_str())
    .bind(&sites)
    .bind(n.enabled)
    .bind(sqlx::types::Json(&n.own_rules))
    .bind(n.on_failure.as_str())
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    write(tx, scope, id, "way_out.added", &n).await?;
    get(tx, id).await
}

pub async fn update(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    id: Uuid,
    c: Changes,
) -> Result<WayOut, Error> {
    let now = get(tx, id).await?;
    let secret = c.secret.filter(|s| !s.is_empty());
    // Another place, or another login: what was checked says nothing about it any more.
    let moved = c.host.is_some()
        || c.port.is_some()
        || c.username.is_some()
        || c.exit_node.is_some()
        || secret.is_some();
    let n = New {
        instance: now.instance,
        label: c.label.unwrap_or(now.label),
        service: now.service,
        kind: now.kind,
        host: given(c.host.or(now.host)),
        port: c.port.or(now.port),
        username: given(c.username.or(now.username)),
        exit_node: given(c.exit_node.or(now.exit_node)),
        secret,
        uses: c.uses.unwrap_or(now.uses),
        rule: c.rule.unwrap_or(now.rule),
        own_rules: c.own_rules.unwrap_or(now.own_rules),
        on_failure: c.on_failure.unwrap_or(now.on_failure),
        sites: c.sites.unwrap_or(now.sites),
        enabled: c.enabled.unwrap_or(now.enabled),
    };
    let sites = check(&n, now.has_secret)?;
    // The password of one proxy is never sent to another one somebody names after it.
    let before = row(tx, id).await?;
    if now.has_secret && n.secret.is_none() && (n.host != before.text("host") || n.port != before.port()) {
        return Err(Error::field("secret", "again"));
    }
    let done = sqlx::query(
        "UPDATE ways_out SET label = $2, config = $3, uses = $4, rule = $5, sites = $6, enabled = $7,
                own_rules = $9, on_failure = $10,
                status = CASE WHEN $8 THEN 'unchecked' ELSE status END, updated_at = now()
          WHERE id = $1",
    )
    .bind(id)
    .bind(n.label.trim())
    .bind(config(&n))
    .bind(n.uses.iter().map(|u| u.as_str()).collect::<Vec<_>>())
    .bind(n.rule.as_str())
    .bind(&sites)
    .bind(n.enabled)
    .bind(moved)
    .bind(sqlx::types::Json(&n.own_rules))
    .bind(n.on_failure.as_str())
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    // One of the instance is seen by everyone, and changed by who manages the server.
    if done.rows_affected() == 0 {
        return Err(Error::forbidden());
    }
    if let Some(s) = &n.secret {
        let sealed = env.seal(scope.tenant_id, id, SECRET_PURPOSE, s.as_bytes())?;
        sqlx::query("UPDATE ways_out SET key_version = $2, wrapped_dek = $3, ciphertext = $4 WHERE id = $1")
            .bind(id)
            .bind(sealed.key_version as i32)
            .bind(sealed.wrapped_dek)
            .bind(sealed.ciphertext)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
    }
    write(tx, scope, id, "way_out.changed", &n).await?;
    get(tx, id).await
}

pub async fn delete(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<(), Error> {
    let now = get(tx, id).await?;
    let done = sqlx::query("DELETE FROM ways_out WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    if done.rows_affected() == 0 {
        return Err(Error::forbidden());
    }
    audit(
        tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("way_out"),
            target_id: Some(id.to_string()),
            metadata: json!({ "kind": now.kind.as_str(), "instance": now.instance }),
            ..AuditEntry::new("way_out.removed", "success")
        },
    )
    .await
}

/// What sites saw at a check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Seen {
    /// This address, in this country.
    Address(String, Option<String>),
    /// The server's own: the traffic does not go through it.
    Same(String, Option<String>),
    Nothing(Failure),
}

/// Writes down what a check saw.
pub async fn checked(tx: &mut Tx, id: Uuid, seen: &Seen) -> Result<WayOut, Error> {
    if matches!(seen, Seen::Address(..)) {
        way_out::is_up(id);
    }
    let (status, address, country) = match seen {
        Seen::Address(a, c) => ("ok", Some(a), c.as_ref()),
        Seen::Same(a, c) => ("same_address", Some(a), c.as_ref()),
        Seen::Nothing(f) => (f.as_str(), None, None),
    };
    sqlx::query(
        "UPDATE ways_out SET status = $2, seen_address = $3, seen_country = $4, checked_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(status)
    .bind(address)
    .bind(country)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    get(tx, id).await
}

/// Through what the traffic goes.
#[derive(Clone)]
enum By {
    Proxy(way_out::WayOut),
    Tunnel(bragnan_tunnels::Ask),
}

static TUNNELS: RwLock<Option<Tunnels>> = RwLock::new(None);

/// The service of the tunnels of this process, for [`Picked::later`]: `None` without one.
pub fn set_tunnels(tunnels: Option<Tunnels>) {
    *TUNNELS.write().unwrap_or_else(PoisonError::into_inner) = tunnels;
}

fn tunnels() -> Option<Tunnels> {
    TUNNELS.read().unwrap_or_else(PoisonError::into_inner).clone()
}

/// The way out a request takes. Nothing is opened before [`Picked::open`].
#[derive(Clone)]
pub struct Picked {
    pub id: Uuid,
    pub label: String,
    /// Taken only after a site refused the server's address.
    pub only_when_refused: bool,
    pub sites: Sites,
    /// When it fails, what goes out by it goes out by the server.
    pub or_directly: bool,
    by: By,
}

impl Picked {
    /// Ready to be used: a tunnel is opened if it is not. Never while a transaction is open: a tunnel takes
    /// seconds the first time.
    pub async fn open(&self, tunnels: Option<&Tunnels>) -> Result<Out, Closed> {
        let way = match (&self.by, tunnels) {
            (By::Proxy(way), _) => Ok(way.clone()),
            (By::Tunnel(_), _) if self.or_directly && way_out::down(self.id) => {
                Err(Failure::Unreachable.into())
            }
            (By::Tunnel(ask), Some(t)) => {
                let way = t.open(self.id, ask).await;
                if way.is_err() && self.or_directly {
                    way_out::is_down(self.id);
                }
                way
            }
            (By::Tunnel(_), None) => Err(Failure::Unreachable.into()),
        };
        match way {
            Ok(way) => Ok(self.chosen(Out::new(way, self.sites.clone()))),
            Err(closed) if self.or_directly => Ok(self.chosen(Out::closed(closed.why, self.sites.clone()))),
            Err(closed) => Err(closed),
        }
    }

    /// The same, opened by the first request that needs it: for what is prepared while a transaction is open.
    /// One that cannot be opened makes each request fail and say why.
    pub fn later(&self) -> Out {
        let out = match &self.by {
            By::Proxy(way) => Out::new(way.clone(), self.sites.clone()),
            By::Tunnel(ask) => {
                let (id, ask) = (self.id, ask.clone());
                let open: way_out::Opener = Arc::new(move || {
                    let ask = ask.clone();
                    Box::pin(async move {
                        match tunnels() {
                            Some(t) => t.open(id, &ask).await.map_err(|closed| closed.why),
                            None => Err(Failure::Unreachable),
                        }
                    })
                });
                Out::later(open, self.sites.clone())
            }
        };
        self.chosen(out)
    }

    fn chosen(&self, out: Out) -> Out {
        if self.or_directly {
            out.or_directly(self.id)
        } else {
            out
        }
    }
}

fn picked(r: Row, env: &Envelope, rule: Rule) -> Result<Option<Picked>, Error> {
    let Some(by) = r.by(env)? else { return Ok(None) };
    Ok(Some(Picked {
        id: r.id,
        only_when_refused: rule == Rule::Refused,
        or_directly: r.on_failure == OnFailure::Server.as_str(),
        sites: if rule == Rule::Sites {
            Sites::These(r.sites)
        } else {
            Sites::All
        },
        label: r.label,
        by,
    }))
}

/// One way out, whatever it is for: to check it.
pub async fn one(tx: &mut Tx, env: &Envelope, id: Uuid) -> Result<Picked, Error> {
    let r = row(tx, id).await?;
    // Every site goes by it, and its failure is what is looked for.
    let mut p = picked(r, env, Rule::Always)?.ok_or_else(Error::not_found)?;
    p.or_directly = false;
    Ok(p)
}

/// The way out of what the caller does: their own first, then the instance's. One that was found to leave the
/// server's address in sight is not taken: it would promise what it does not do.
pub async fn pick(tx: &mut Tx, env: &Envelope, what: Use) -> Result<Option<Picked>, Error> {
    let first: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SELECT} WHERE enabled AND $1 = ANY (uses) AND status <> 'same_address'
          ORDER BY (user_id IS NULL), created_at LIMIT 1"
    )))
    .bind(what.as_str())
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    let Some(r) = first else { return Ok(None) };
    let of_all = Rule::parse(&r.rule).unwrap_or(Rule::Always);
    let own = r.own_rules.get(what.as_str()).copied();
    picked(r, env, what.rule(of_all, own))
}

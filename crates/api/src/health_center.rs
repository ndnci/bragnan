//! Health center (H-001): checks with a category, a status and the facts behind it. The web app
//! turns ids and facts into sentences and guided actions; nothing here is free text.
//!
//! Statuses: `ok`, `warning`, `critical`, `unknown` (Bragnan cannot tell, which is never shown as
//! OK) and `off` (an optional feature that is not set up). Administrators see the instance
//! checks; everyone sees the checks about their own account.

use std::path::Path;
use std::time::Duration;

use bragnan_agent::feature_requests::Setup;
use bragnan_agent::memory::DEFAULT_LOCAL_MODEL;
use bragnan_agent::security_check::{self, State};
use bragnan_core::config::SearchService;
use bragnan_db::{Scope, sqlx};
use bragnan_local_models::machine::Rating;
use serde::Serialize;
use serde_json::{Value, json};
use utoipa::ToSchema;

use crate::state::AppState;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = HealthCategory)]
pub enum Category {
    Required,
    Recommended,
    Optional,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = HealthStatus)]
pub enum Status {
    Critical,
    Warning,
    Unknown,
    Off,
    /// It needs care, and an administrator left it as it is on purpose (ADR-0198).
    Accepted,
    Ok,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
#[schema(as = HealthCheck)]
pub struct Check {
    /// Stable id; also the translation key of its title, explanation and action.
    pub id: &'static str,
    pub category: Category,
    pub status: Status,
    /// Values for the explanation (counts, sizes, dates). Never secrets.
    #[schema(value_type = Object)]
    pub facts: Value,
    /// It is about what somebody could do here, rather than about what works.
    pub security: bool,
    /// An administrator may leave it as it is: it comes back when what is found changes.
    pub can_accept: bool,
}

/// The checks about security, besides those of [`security_check`].
const SECURITY: [&str; 8] = [
    "own_sign_in",
    "own_access",
    "https",
    "vault_keys",
    "code_sandbox",
    "malware_scan",
    "updates",
    "robot_check",
];

fn check(id: &'static str, category: Category, status: Status, facts: Value) -> Check {
    Check {
        id,
        category,
        status,
        facts,
        security: SECURITY.contains(&id) || security_check::CHOICES.contains(&id),
        can_accept: false,
    }
}

/// A worker that has not reported for this long is considered stopped.
const WORKER_SILENCE: Duration = Duration::from_secs(120);

/// Runs every check the caller may see, sorted worst first.
pub async fn run(state: &AppState, scope: Scope, admin: bool) -> Vec<Check> {
    let mut out = vec![own_sign_in(state, scope).await, own_access(state, scope).await];
    if admin {
        out.extend(instance(state).await);
    }
    out.sort_by_key(|c| (c.status, c.category as u8));
    out
}

/// The instance checks only (administrators, and `bragnan doctor`), sorted worst first.
pub async fn instance(state: &AppState) -> Vec<Check> {
    let mut out = vec![
        database(state).await,
        worker(state).await,
        queue(state).await,
        disk(&state.cfg.storage_dir),
        memory(),
        host(state).await,
        given_up(state).await,
        limits(state).await,
        https(state),
        vault_keys(state).await,
        models(state).await,
        budgets(state).await,
        backups(state).await,
        email(state).await,
        malware_scan(state).await,
        web_search(state).await,
        memory_search(state).await,
        chat_apps(state),
        code_sandbox(state).await,
        voice(state).await,
        local_models(state).await,
        single_sign_on(state),
        robot_check(state),
        updates(state).await,
    ];
    out.extend(security(state).await);
    out.sort_by_key(|c| (c.status, c.category as u8));
    out
}

async fn scalar_i64(state: &AppState, sql: &'static str) -> Option<i64> {
    sqlx::query_scalar::<_, i64>(sql)
        .fetch_one(state.db.system())
        .await
        .ok()
}

async fn database(state: &AppState) -> Check {
    match state.db.migration_status().await {
        Ok((applied, pending)) if pending.is_empty() => check(
            "database",
            Category::Required,
            Status::Ok,
            json!({ "migrations": applied.len() }),
        ),
        Ok((_, pending)) => check(
            "database",
            Category::Required,
            Status::Critical,
            json!({ "pending": pending.len() }),
        ),
        Err(_) => check("database", Category::Required, Status::Critical, json!({})),
    }
}

async fn worker(state: &AppState) -> Check {
    let row: Option<(i64, Option<f64>)> = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE last_seen_at > now() - make_interval(secs => $1)),
                extract(epoch FROM now() - max(last_seen_at))::float8
         FROM worker_heartbeats",
    )
    .bind(WORKER_SILENCE.as_secs_f64())
    .fetch_optional(state.db.system())
    .await
    .ok()
    .flatten();
    match row {
        Some((alive, _)) if alive > 0 => check(
            "worker",
            Category::Required,
            Status::Ok,
            json!({ "workers": alive }),
        ),
        Some((_, Some(silent))) => check(
            "worker",
            Category::Required,
            Status::Critical,
            json!({ "silent_minutes": (silent / 60.0).round() as i64 }),
        ),
        Some((_, None)) => check(
            "worker",
            Category::Required,
            Status::Critical,
            json!({ "never": true }),
        ),
        None => check("worker", Category::Required, Status::Unknown, json!({})),
    }
}

async fn queue(state: &AppState) -> Check {
    let dead = scalar_i64(state, "SELECT count(*) FROM jobs WHERE status = 'dead'").await;
    let late = scalar_i64(
        state,
        "SELECT count(*) FROM jobs WHERE status = 'queued' AND run_at < now() - interval '5 minutes'",
    )
    .await;
    match (dead, late) {
        (Some(dead), Some(late)) => check(
            "queue",
            Category::Required,
            if dead > 0 || late > 0 {
                Status::Warning
            } else {
                Status::Ok
            },
            json!({ "dead": dead, "late": late }),
        ),
        _ => check("queue", Category::Required, Status::Unknown, json!({})),
    }
}

/// Free space on the file system holding the storage directory.
fn disk(dir: &Path) -> Check {
    let dir = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let Ok(disks) = sysinfo::Disks::new_with_refreshed_list() else {
        return check("disk", Category::Required, Status::Unknown, json!({}));
    };
    let best = disks
        .iter()
        .filter(|d| dir.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len());
    let Some(d) = best else {
        return check("disk", Category::Required, Status::Unknown, json!({}));
    };
    let (free, total) = (d.available_space(), d.total_space().max(1));
    let percent = free.saturating_mul(100) / total;
    // Both a share and an absolute floor: 3% of a large disk is still plenty, 20% of a tiny one is not.
    let status = if percent < 2 || free < 2 << 30 {
        Status::Critical
    } else if percent < 10 || free < 10 << 30 {
        Status::Warning
    } else {
        Status::Ok
    };
    check(
        "disk",
        Category::Required,
        status,
        json!({ "free_bytes": free, "total_bytes": total, "free_percent": percent }),
    )
}

/// Memory left, within the container's limit when there is one.
fn memory() -> Check {
    let Ok(mut sys) = sysinfo::System::new() else {
        return check("memory", Category::Recommended, Status::Unknown, json!({}));
    };
    sys.refresh_memory();
    let (free, total) = match sys.cgroup_limits() {
        Some(l) if l.total_memory > 0 => (l.free_memory, l.total_memory),
        _ => (sys.available_memory(), sys.total_memory()),
    };
    if total == 0 {
        return check("memory", Category::Recommended, Status::Unknown, json!({}));
    }
    let percent = free.saturating_mul(100) / total;
    check(
        "memory",
        Category::Recommended,
        if percent < 10 { Status::Warning } else { Status::Ok },
        json!({ "free_bytes": free, "total_bytes": total, "free_percent": percent }),
    )
}

fn https(state: &AppState) -> Check {
    let url = &state.cfg.public_url;
    let local = url::Url::parse(url)
        .ok()
        .and_then(|u| {
            u.host_str()
                .map(|h| matches!(h, "localhost" | "127.0.0.1" | "[::1]"))
        })
        .unwrap_or(false);
    let production = state.cfg.mode == bragnan_core::config::Mode::Production;
    let status = if url.starts_with("https://") || local {
        Status::Ok
    } else if production {
        Status::Critical
    } else {
        Status::Warning
    };
    check(
        "https",
        Category::Required,
        status,
        json!({ "https": url.starts_with("https://"), "local": local }),
    )
}

async fn vault_keys(state: &AppState) -> Check {
    let current = i64::from(state.envelope.keyring().current_version());
    match bragnan_vault::rewrap::status(&state.db).await {
        Ok(counts) => {
            let outdated: i64 = counts
                .iter()
                .filter(|(v, _)| i64::from(*v) < current)
                .map(|(_, n)| n)
                .sum();
            let rotating = outdated > 0 && bragnan_vault::rewrap::running(&state.db).await.unwrap_or(false);
            check(
                "vault_keys",
                Category::Required,
                if outdated > 0 { Status::Warning } else { Status::Ok },
                json!({ "key_version": current, "outdated": outdated, "rotating": rotating }),
            )
        }
        Err(_) => check("vault_keys", Category::Required, Status::Unknown, json!({})),
    }
}

/// How the instance is set up, seen from what it lets happen (ADR-0198).
async fn security(state: &AppState) -> Vec<Check> {
    let found = security_check::instance(&state.db, &state.cfg).await;
    let accepted = security_check::accepted(&state.db, &found)
        .await
        .unwrap_or_default();
    found
        .into_iter()
        .map(|f| {
            let left = accepted.get(f.id).filter(|_| f.state == State::Care);
            let status = match f.state {
                State::Care if left.is_some() => Status::Accepted,
                State::Care => Status::Warning,
                State::Well => Status::Ok,
                State::Off => Status::Off,
                State::Unknown => Status::Unknown,
            };
            let mut facts = f.facts;
            if let Some(at) = left {
                facts["accepted_at"] = at.unix_timestamp().into();
            }
            let mut check = check(f.id, Category::Recommended, status, facts);
            check.can_accept = f.state == State::Care;
            check
        })
        .collect()
}

/// The person's own tokens and devices that nothing used for months.
async fn own_access(state: &AppState, scope: Scope) -> Check {
    const ID: &str = "own_access";
    let read = async {
        let mut tx = state.db.scoped(scope).await?;
        security_check::idle_access(&mut tx).await
    };
    match read.await {
        Ok((tokens, devices)) => check(
            ID,
            Category::Recommended,
            if tokens + devices > 0 {
                Status::Warning
            } else {
                Status::Ok
            },
            json!({ "tokens": tokens, "devices": devices, "days": security_check::IDLE_ACCESS_DAYS }),
        ),
        Err(_) => check(ID, Category::Recommended, Status::Unknown, json!({})),
    }
}

async fn own_sign_in(state: &AppState, scope: Scope) -> Check {
    let row: Option<(bool, bool)> = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM user_totp WHERE id = $1 AND confirmed_at IS NOT NULL),
                EXISTS (SELECT 1 FROM user_passkeys WHERE user_id = $1)",
    )
    .bind(scope.user_id)
    .fetch_optional(state.db.system())
    .await
    .ok()
    .flatten();
    match row {
        Some((totp, passkey)) => check(
            "own_sign_in",
            Category::Recommended,
            if totp || passkey {
                Status::Ok
            } else {
                Status::Warning
            },
            json!({ "two_step": totp, "passkey": passkey }),
        ),
        None => check("own_sign_in", Category::Recommended, Status::Unknown, json!({})),
    }
}

async fn models(state: &AppState) -> Check {
    match scalar_i64(state, "SELECT count(*) FROM model_providers WHERE thinks").await {
        Some(0) => check(
            "models",
            Category::Required,
            Status::Warning,
            json!({ "providers": 0 }),
        ),
        Some(n) => check(
            "models",
            Category::Required,
            Status::Ok,
            json!({ "providers": n }),
        ),
        None => check("models", Category::Required, Status::Unknown, json!({})),
    }
}

async fn budgets(state: &AppState) -> Check {
    match scalar_i64(state, "SELECT count(*) FROM budgets").await {
        Some(0) => check(
            "budgets",
            Category::Recommended,
            Status::Warning,
            json!({ "budgets": 0 }),
        ),
        Some(n) => check(
            "budgets",
            Category::Recommended,
            Status::Ok,
            json!({ "budgets": n }),
        ),
        None => check("budgets", Category::Recommended, Status::Unknown, json!({})),
    }
}

/// A good backup older than this is worth a warning.
const BACKUP_AGE_DAYS: i64 = 7;

/// Backups as the backup scripts record them (`backup_runs`: install.sh, the all-in-one image,
/// `make backup`), or made by the host when the administrator says so.
async fn backups(state: &AppState) -> Check {
    const ID: &str = "backups";
    let by_host: bool = sqlx::query_scalar("SELECT backups_by_host FROM instance_settings")
        .fetch_optional(state.db.system())
        .await
        .ok()
        .flatten()
        .unwrap_or(false);
    if by_host || state.cfg.backups_by_host {
        return check(ID, Category::Recommended, Status::Ok, json!({ "by_host": true }));
    }
    let row: Option<(Option<i64>, Option<bool>, Option<bool>)> = sqlx::query_as(
        "SELECT (extract(epoch FROM now() - max(at) FILTER (WHERE ok)) / 86400)::bigint,
                bool_or(NOT ok AND at > coalesce((SELECT max(at) FROM backup_runs WHERE ok), '-infinity')),
                (array_agg(encrypted ORDER BY at DESC) FILTER (WHERE ok))[1]
           FROM backup_runs",
    )
    .fetch_optional(state.db.system())
    .await
    .ok()
    .flatten();
    let (days, failed, encrypted) = row.unwrap_or((None, None, None));
    let manager = state.manager.is_some();
    match (days, failed.unwrap_or(false)) {
        (_, true) => check(
            ID,
            Category::Recommended,
            Status::Warning,
            json!({ "failed": true, "days": days, "manager": manager }),
        ),
        (None, _) => check(
            ID,
            Category::Recommended,
            Status::Warning,
            json!({ "never": true, "manager": manager }),
        ),
        (Some(d), _) if d > BACKUP_AGE_DAYS => check(
            ID,
            Category::Recommended,
            Status::Warning,
            json!({ "days": d, "encrypted": encrypted, "manager": manager }),
        ),
        (Some(d), _) => check(
            ID,
            Category::Recommended,
            Status::Ok,
            json!({ "days": d, "encrypted": encrypted, "manager": manager }),
        ),
    }
}

async fn email(state: &AppState) -> Check {
    match state.outgoing.is_set(state.db.system()).await {
        Ok(true) => check("email", Category::Optional, Status::Ok, json!({})),
        Ok(false) => check("email", Category::Optional, Status::Off, json!({})),
        Err(_) => check("email", Category::Optional, Status::Unknown, json!({})),
    }
}

/// The server itself, whatever runs on it (ADR-0127): how busy it is, and whether Bragnan's own
/// optional work waits because of it.
async fn host(state: &AppState) -> Check {
    const ID: &str = "host";
    let strain: Option<(String, f64, i32, f64)> = sqlx::query_as(
        "SELECT cause, load, cores, memory_free FROM host_strain WHERE seen_at > now() - interval '3 minutes'",
    )
    .fetch_optional(state.db.system())
    .await
    .unwrap_or_default();
    let round = |n: f64| (n * 10.0).round() / 10.0;
    let facts = |cause: Option<&str>, load: f64, cores: i64, free: f64, waits: bool| json!({ "cause": cause, "load": round(load), "cores": cores, "memory_free": free.round(), "waits": waits });
    if let Some((cause, load, cores, free)) = strain {
        let facts = facts(Some(&cause), load, cores.into(), free, true);
        return check(ID, Category::Recommended, Status::Warning, facts);
    }
    let Some(s) = bragnan_core::host::Sample::read() else {
        return check(ID, Category::Recommended, Status::Unknown, json!({}));
    };
    let cause = s.trouble(None, false);
    check(
        ID,
        Category::Recommended,
        if cause.is_some() {
            Status::Warning
        } else {
            Status::Ok
        },
        facts(
            cause.map(bragnan_core::host::Cause::as_str),
            s.load,
            s.cores.into(),
            s.memory_free,
            false,
        ),
    )
}

/// What Bragnan tried several times and stopped trying (ADR-0127), until something changes.
async fn given_up(state: &AppState) -> Check {
    const ID: &str = "given_up";
    match bragnan_db::tries::stopped(state.db.system()).await {
        Ok(stopped) if stopped.is_empty() => check(ID, Category::Recommended, Status::Ok, json!({})),
        Ok(stopped) => {
            let items: Vec<Value> = stopped
                .iter()
                .map(|t| {
                    json!({ "kind": t.kind, "error": t.error, "tries": t.failures,
                            "since": t.first_at.unix_timestamp() })
                })
                .collect();
            check(
                ID,
                Category::Recommended,
                Status::Warning,
                json!({ "count": items.len(), "items": items }),
            )
        }
        Err(_) => check(ID, Category::Recommended, Status::Unknown, json!({})),
    }
}

/// What was often full in the last week (ADR-0142).
async fn limits(state: &AppState) -> Check {
    const ID: &str = "limits";
    match bragnan_notify::blocks::lately(&state.db).await {
        Ok(met) => {
            let often = i32::try_from(bragnan_core::blocks::often()).unwrap_or(i32::MAX);
            let items: Vec<Value> = met
                .iter()
                .filter(|m| m.times >= often)
                .map(|m| {
                    json!({ "kind": m.kind, "times": m.times, "limit": m.at_limit,
                            "recommended": m.recommended, "since": m.since.unix_timestamp() })
                })
                .collect();
            let status = if items.is_empty() {
                Status::Ok
            } else {
                Status::Warning
            };
            check(
                ID,
                Category::Recommended,
                status,
                json!({ "count": items.len(), "items": items }),
            )
        }
        Err(_) => check(ID, Category::Recommended, Status::Unknown, json!({})),
    }
}

/// The antivirus chosen in Administration, else the environment's.
async fn malware_scan(state: &AppState) -> Check {
    let chosen = bragnan_files::scan::address(state.db.system(), state.cfg.files.clamav_addr.as_deref())
        .await
        .ok()
        .flatten();
    let Some(addr) = chosen else {
        return check("malware_scan", Category::Optional, Status::Off, json!({}));
    };
    let reachable = tokio::time::timeout(Duration::from_secs(2), tokio::net::TcpStream::connect(addr))
        .await
        .is_ok_and(|r| r.is_ok());
    check(
        "malware_scan",
        Category::Optional,
        if reachable { Status::Ok } else { Status::Warning },
        json!({ "reachable": reachable }),
    )
}

/// The service that searches the web. Only the one an administrator runs is asked whether it answers: a
/// search in the others is counted, and sometimes paid.
async fn web_search(state: &AppState) -> Check {
    const ID: &str = "web_search";
    let Some(web) = &state.cfg.research_sources.web else {
        return check(ID, Category::Optional, Status::Off, json!({}));
    };
    let service = web.service.title();
    if web.service != SearchService::Searxng {
        return check(ID, Category::Optional, Status::Ok, json!({ "service": service }));
    }
    let address = url::Url::parse(&web.url)
        .ok()
        .and_then(|u| Some((u.host_str()?.to_owned(), u.port_or_known_default()?)));
    let reachable = match address {
        Some((host, port)) => {
            let connect = tokio::net::TcpStream::connect((host.trim_matches(['[', ']']), port));
            tokio::time::timeout(Duration::from_secs(2), connect)
                .await
                .is_ok_and(|r| r.is_ok())
        }
        None => false,
    };
    check(
        ID,
        Category::Optional,
        if reachable { Status::Ok } else { Status::Warning },
        json!({ "service": service, "reachable": reachable }),
    )
}

/// Memory and files found by what they mean (ADR-0062). Without it, search uses words only.
async fn memory_search(state: &AppState) -> Check {
    const ID: &str = "memory_search";
    let read: Result<(String, Option<String>, Option<String>), _> = sqlx::query_as(
        "SELECT embedding_mode, embedding_model, embedding_active FROM instance_settings LIMIT 1",
    )
    .fetch_one(state.db.system())
    .await;
    let Ok((mode, model, active)) = read else {
        return check(ID, Category::Optional, Status::Unknown, json!({}));
    };
    // The stand-in of the tests plays the model that is not there.
    let there = mode != "local"
        || state.cfg.mode.allows_fake_providers()
        || state
            .embedders
            .store()
            .version(model.as_deref().unwrap_or(DEFAULT_LOCAL_MODEL))
            .is_some();
    match active {
        _ if mode == "off" || !there => check(ID, Category::Optional, Status::Off, json!({})),
        Some(_) => check(ID, Category::Optional, Status::Ok, json!({})),
        // What there is to search is being prepared. What fails for good is in `given_up`.
        None => check(ID, Category::Optional, Status::Ok, json!({ "preparing": true })),
    }
}

/// The chat apps people can talk to their assistant from.
fn chat_apps(state: &AppState) -> Check {
    const ID: &str = "chat_apps";
    let apps = Setup::new(&state.cfg, &state.chats).chat_apps;
    if apps.is_empty() {
        check(ID, Category::Optional, Status::Off, json!({}))
    } else {
        check(
            ID,
            Category::Optional,
            Status::Ok,
            json!({ "apps": apps.join(", ") }),
        )
    }
}

/// The code sandbox (X-003): reachable, its engine answering, whether runs get the stronger
/// gVisor isolation or only a hardened container, and its browser when the browser tools are on.
async fn code_sandbox(state: &AppState) -> Check {
    const ID: &str = "code_sandbox";
    let Some(client) = bragnan_sandbox::client::SandboxClient::from_config(&state.cfg) else {
        return check(ID, Category::Optional, Status::Off, json!({}));
    };
    let initial = bragnan_agent::sandbox_features::Features::from_config(&state.cfg);
    let on = bragnan_agent::sandbox_features::for_instance(state.db.system(), initial).await;
    let browser_on = on.unwrap_or(initial).browser;
    let (health, silent) = tokio::join!(client.health(), super::routes::sandbox_machines::silent(&client));
    let mut found = match health {
        // It turned itself off: nothing starts in it, and it says why (ADR-0127).
        Ok(h) if h.off.is_some() || h.engine && h.starts == Some(false) => check(
            ID,
            Category::Optional,
            Status::Warning,
            json!({ "isolation": h.isolation, "network": h.network, "starts": false, "off": h.off }),
        ),
        // Browser tools turned on, but the controller has no browser image (ADR-0028). One that is
        // being downloaded is no trouble.
        Ok(h) if h.engine && browser_on && h.browser_image.is_none() => check(
            ID,
            Category::Optional,
            Status::Warning,
            json!({ "isolation": h.isolation, "network": h.network, "browser_missing": true }),
        ),
        Ok(h) if h.engine && h.isolation == "gvisor" => check(
            ID,
            Category::Optional,
            Status::Ok,
            json!({ "isolation": h.isolation, "network": h.network }),
        ),
        Ok(h) if h.engine => check(
            ID,
            Category::Optional,
            Status::Warning,
            json!({ "isolation": h.isolation, "network": h.network }),
        ),
        Ok(_) => check(
            ID,
            Category::Optional,
            Status::Warning,
            json!({ "reachable": true, "engine": false }),
        ),
        Err(_) => check(
            ID,
            Category::Optional,
            Status::Warning,
            json!({ "reachable": false }),
        ),
    };
    // The others and this server still do the work of a machine that takes none (ADR-0209).
    if !silent.is_empty()
        && let Some(facts) = found.facts.as_object_mut()
    {
        facts.insert("machines".into(), silent.join(", ").into());
        found.status = Status::Warning;
    }
    found
}

/// The instance's voice service (VO-001): reachable, with models installed, and the machine fit
/// for them.
async fn voice(state: &AppState) -> Check {
    const ID: &str = "voice";
    let Some(service) = state.voice.as_ref() else {
        return check(ID, Category::Optional, Status::Off, json!({}));
    };
    let Ok(status) = service.status().await else {
        return check(
            ID,
            Category::Optional,
            Status::Warning,
            json!({ "reachable": false }),
        );
    };
    let installed: Vec<_> = status.models.iter().filter(|m| m.installed).collect();
    let count = |kind: &str| installed.iter().filter(|m| m.kind == kind).count();
    let (stt, tts) = (count("stt"), count("tts"));
    let unfit: Vec<&str> = installed
        .iter()
        .filter(|m| m.assessment.rating == "not_recommended")
        .map(|m| m.name.as_str())
        .collect();
    let facts = json!({ "stt": stt, "tts": tts, "installed": installed.len(), "unfit": unfit.join(", ") });
    // Without a voice, each device reads aloud with its own.
    if stt == 0 || !unfit.is_empty() {
        check(ID, Category::Optional, Status::Warning, facts)
    } else {
        check(ID, Category::Optional, Status::Ok, facts)
    }
}

/// The models that run on this server (ADR-0087): the part that runs them answers, with room left
/// for them, and nothing failed to install.
async fn local_models(state: &AppState) -> Check {
    const ID: &str = "local_models";
    let Some(service) = state.local_models.as_ref() else {
        return check(ID, Category::Optional, Status::Off, json!({}));
    };
    let Ok(status) = service.status(&state.db).await else {
        return check(
            ID,
            Category::Optional,
            Status::Warning,
            json!({ "reachable": false }),
        );
    };
    let failed: Vec<&str> = status
        .installing
        .iter()
        .filter(|i| i.state == "failed")
        .map(|i| i.name.as_str())
        .collect();
    let unfit: Vec<&str> = status
        .installed
        .iter()
        .filter(|m| m.assessment.rating == Rating::CannotRun)
        .map(|m| m.name.as_str())
        .collect();
    let facts = json!({
        "installed": status.installed.len(),
        "failed": failed.join(", "),
        "unfit": unfit.join(", "),
    });
    let well = failed.is_empty() && unfit.is_empty();
    check(
        ID,
        Category::Optional,
        if well { Status::Ok } else { Status::Warning },
        facts,
    )
}

fn single_sign_on(state: &AppState) -> Check {
    let names: Vec<&str> = [
        state.cfg.oidc.as_ref().map(|o| o.name.as_str()),
        state.cfg.saml.as_ref().map(|s| s.name.as_str()),
        state.cfg.ldap.as_ref().map(|l| l.name.as_str()),
    ]
    .into_iter()
    .flatten()
    .collect();
    if names.is_empty() {
        return check("single_sign_on", Category::Optional, Status::Off, json!({}));
    }
    check(
        "single_sign_on",
        Category::Optional,
        Status::Ok,
        json!({ "name": names.join(", ") }),
    )
}

/// The check against robots of the sign-in (ADR-0278): Bragnan's own replaces its service while that one is in trouble.
fn robot_check(state: &AppState) -> Check {
    let Some(set) = state.cfg.robot_check.as_ref() else {
        return check("robot_check", Category::Optional, Status::Off, json!({}));
    };
    let trouble = state.robot_checks.trouble();
    let status = if trouble.is_some() {
        Status::Warning
    } else {
        Status::Ok
    };
    check(
        "robot_check",
        Category::Optional,
        status,
        json!({ "service": set.service.as_str(), "trouble": trouble }),
    )
}

/// Whether a newer release is offered (H-003); off until update checks are set up.
async fn updates(state: &AppState) -> Check {
    if state.cfg.updates.is_none() {
        return check("updates", Category::Optional, Status::Off, json!({}));
    }
    let on: bool = sqlx::query_scalar("SELECT checks_on FROM update_status")
        .fetch_optional(state.db.system())
        .await
        .ok()
        .flatten()
        .unwrap_or(true);
    if !on {
        return check(
            "updates",
            Category::Optional,
            Status::Off,
            json!({ "switched_off": true }),
        );
    }
    let row: Option<(Option<String>, bool)> =
        sqlx::query_as("SELECT error, checked_at IS NOT NULL FROM update_status")
            .fetch_optional(state.db.system())
            .await
            .ok()
            .flatten();
    let newest = crate::routes::updates::offered(state)
        .await
        .ok()
        .and_then(|r| r.into_iter().next());
    // While a version is being published its list is away for a while: nothing is wrong here.
    let row = row.map(|(error, checked)| (error.filter(|e| e != "not_published"), checked));
    match row {
        Some((None, _)) if let Some(latest) = newest => check(
            "updates",
            Category::Optional,
            Status::Warning,
            json!({ "latest": latest.version, "current": env!("CARGO_PKG_VERSION") }),
        ),
        Some((None, true)) => check(
            "updates",
            Category::Optional,
            Status::Ok,
            json!({ "current": env!("CARGO_PKG_VERSION") }),
        ),
        Some((Some(error), _)) => check(
            "updates",
            Category::Optional,
            Status::Unknown,
            json!({ "error": error }),
        ),
        _ => check("updates", Category::Optional, Status::Unknown, json!({})),
    }
}

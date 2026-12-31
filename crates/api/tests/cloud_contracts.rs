//! Contract tests for the cloud integration contracts (`contracts/cloud`, ADR-0035).
//!
//! The control plane lives in a private repository; these tests hold this side to the contracts:
//! the documents are valid and their examples pass or fail as labelled, and what Bragnan really
//! produces fits them — the discovery document a directory entry is made from, the readiness probe
//! the data plane reports, the statistics export a usage report is built from, and the settings
//! the control plane may set, which the real configuration parser must accept.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::sqlx;
use bragnan_db::testing::fresh_db;
use bragnan_identity::bootstrap::{self, BootstrapState};
use bragnan_identity::pairing::verify_discovery;
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

const PASSWORD: &str = "correct horse battery staple";

fn contracts() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contracts/cloud/v1")
}

fn read(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap())
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// A validator for one definition of a contract schema, with formats checked.
fn validator(file: &str, def: &str) -> jsonschema::Validator {
    let doc = read(&contracts().join(format!("{file}.schema.json")));
    assert!(doc["$defs"][def].is_object(), "{file} has no definition {def}");
    let schema = json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$defs": doc["$defs"],
        "$ref": format!("#/$defs/{def}"),
    });
    jsonschema::draft202012::options()
        .should_validate_formats(true)
        .build(&schema)
        .unwrap_or_else(|e| panic!("{file}#{def}: {e}"))
}

fn assert_valid(file: &str, def: &str, value: &Value) {
    let v = validator(file, def);
    let errors: Vec<String> = v.iter_errors(value).map(|e| e.to_string()).collect();
    assert!(errors.is_empty(), "{file}#{def}: {errors:?}\n{value:#}");
}

#[test]
fn documents_are_valid_and_examples_pass_or_fail_as_labelled() {
    let dir = contracts();
    // Every schema compiles, and every reference of the OpenAPI documents resolves.
    let mut defs: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for file in ["directory", "data-plane", "metering", "subscription"] {
        let doc = read(&dir.join(format!("{file}.schema.json")));
        assert_eq!(
            doc["$schema"], "https://json-schema.org/draft/2020-12/schema",
            "{file}"
        );
        assert!(
            doc["description"].as_str().is_some_and(|d| d.len() > 40),
            "{file} explains itself"
        );
        let names: BTreeSet<String> = doc["$defs"].as_object().unwrap().keys().cloned().collect();
        for name in &names {
            validator(file, name);
        }
        defs.insert(format!("{file}.schema.json"), names);
    }
    for file in ["directory.openapi.json", "data-plane.openapi.json"] {
        let doc = read(&dir.join(file));
        assert_eq!(doc["openapi"], "3.1.0", "{file}");
        assert!(
            doc["info"]["version"].as_str().unwrap().starts_with("1."),
            "{file} is v1"
        );
        assert!(
            doc["components"]["securitySchemes"]
                .as_object()
                .is_some_and(|s| !s.is_empty()),
            "{file} says how callers authenticate"
        );
        let text = doc.to_string();
        let mut refs = 0;
        for part in text.split("\"$ref\":\"./").skip(1) {
            let target = &part[..part.find('"').unwrap()];
            let (schema, def) = target
                .split_once("#/$defs/")
                .unwrap_or_else(|| panic!("{file}: bad ref {target}"));
            assert!(
                defs.get(schema).is_some_and(|d| d.contains(def)),
                "{file}: {target} does not exist"
            );
            refs += 1;
        }
        assert!(refs > 3, "{file} uses the schemas");
        let mut ids = BTreeSet::new();
        for (path, item) in doc["paths"].as_object().unwrap() {
            for (method, op) in item.as_object().unwrap() {
                if method == "parameters" {
                    continue;
                }
                let id = op["operationId"]
                    .as_str()
                    .unwrap_or_else(|| panic!("{file} {method} {path}: no operationId"));
                assert!(ids.insert(id.to_owned()), "{file}: duplicate operationId {id}");
                assert!(
                    op["responses"].as_object().is_some_and(|r| !r.is_empty()),
                    "{file} {id}: responses"
                );
            }
        }
    }
    // Examples: <schema>.<Definition>.<label>.json, under valid/ or invalid/.
    let mut seen = 0;
    for (sub, expect_valid) in [("valid", true), ("invalid", false)] {
        for entry in std::fs::read_dir(dir.join("examples").join(sub)).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let mut parts = name.split('.');
            let (file, def) = (parts.next().unwrap(), parts.next().unwrap());
            let valid = validator(file, def).is_valid(&read(&path));
            assert_eq!(valid, expect_valid, "examples/{sub}/{name}");
            seen += 1;
        }
    }
    assert!(seen >= 20, "{seen} examples");
}

#[test]
fn settings_the_control_plane_may_set_exist_are_not_secrets_and_parse() {
    let config_source = include_str!("../../core/src/config.rs");
    let schema = read(&contracts().join("data-plane.schema.json"));
    let settings = schema["$defs"]["Settings"]["properties"].as_object().unwrap();
    let features: BTreeSet<String> = read(&contracts().join("../../features.json"))["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["id"].as_str().unwrap().to_owned())
        .collect();
    for key in settings.keys() {
        // The switch of a feature is read by the name of the feature.
        let feature = key.strip_prefix("BRAGNAN_FEATURE_").map(str::to_lowercase);
        assert!(
            match &feature {
                Some(id) => features.contains(id),
                None => config_source.contains(&format!("\"{key}\"")),
            },
            "{key} is not a setting Bragnan reads"
        );
        for word in ["PASSWORD", "SECRET", "TOKEN", "KEY", "DATABASE", "PRIVATE"] {
            assert!(!key.contains(word), "{key} must not be set by the control plane");
        }
        // The mode of the instance; a name such as `…_MODEL` is something else.
        assert!(
            !key.ends_with("MODE"),
            "{key} must not be set by the control plane"
        );
    }
    for setting in schema["$defs"]["SecretRef"]["properties"]["setting"]["enum"]
        .as_array()
        .unwrap()
    {
        let s = setting.as_str().unwrap();
        assert!(
            s.ends_with("_FILE") && config_source.contains(&format!("\"{s}\"")),
            "{s}"
        );
    }

    // The example spec's settings, with what the data plane itself provides, make a configuration
    // the real parser accepts in production.
    let spec = read(&contracts().join("examples/valid/data-plane.InstanceSpec.shared-gvisor.json"));
    let secret = std::env::temp_dir().join(format!("bragnan-contract-{}", Uuid::now_v7()));
    std::fs::write(&secret, "a-mounted-secret-0123456789\n").unwrap();
    let mut env: BTreeMap<String, String> = spec["settings"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_owned()))
        .collect();
    for s in spec["secrets"].as_array().unwrap() {
        env.insert(
            s["setting"].as_str().unwrap().to_owned(),
            secret.to_string_lossy().into_owned(),
        );
    }
    env.insert("BRAGNAN_MODE".into(), "production".into());
    env.insert(
        "DATABASE_URL".into(),
        "postgres://bragnan_owner:x@postgres:5432/bragnan".into(),
    );
    let cfg = Config::from_lookup(|k| env.get(k).cloned());
    std::fs::remove_file(&secret).ok();
    let cfg = cfg.unwrap_or_else(|e| panic!("the real configuration refuses the contract's settings: {e}"));
    assert_eq!(cfg.public_url, "https://ada.hosted.example.org");
    assert!(cfg.secure_cookies());
    let managed = cfg.managed_provider.expect("the provider the host supplies");
    assert_eq!(
        (managed.base_url.as_str(), managed.model.as_deref()),
        ("https://models.hosted.example.org/v1/", Some("vendor/model-1"))
    );
    assert_eq!(managed.api_key.expose(), "a-mounted-secret-0123456789");
    // The customer signs in with the host's provider: no setup link, and the people the host
    // lets in get their account at their first visit.
    let oidc = cfg.oidc.expect("sign-in with the host's provider");
    assert_eq!(oidc.owner_subject.as_deref(), Some("u1842"));
    assert!(oidc.create_accounts && !oidc.link_by_email);
    assert_eq!(
        (
            managed.profiles.economical.as_deref(),
            managed.profiles.balanced.as_deref(),
            managed.profiles.performance.as_deref(),
            managed.profiles.light.as_deref()
        ),
        (
            Some("vendor/model-small"),
            None,
            Some("vendor/model-large"),
            Some("vendor/model-tiny")
        )
    );
}

// --- Against a running API --------------------------------------------------------------------

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, String) {
    let res = app.clone().oneshot(req).await.expect("response");
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = res.into_body().collect().await.expect("body").to_bytes();
    (status, headers, String::from_utf8_lossy(&bytes).into_owned())
}

fn get(uri: &str) -> Request<Body> {
    Request::get(uri).body(Body::empty()).unwrap()
}

async fn app(db: &bragnan_db::Db) -> Router {
    let storage = std::env::temp_dir().join(format!("bragnan-contract-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&storage).unwrap();
    let cfg = Config::from_lookup(|k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("https://bragnan.example.org".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        _ => None,
    })
    .expect("config");
    let envelope = bragnan_vault::Envelope::new(Arc::new(bragnan_vault::Keyring::from_key(1, [8u8; 32])));
    router(AppState::new(cfg, db.clone(), envelope))
}

/// ADR-0055: the control plane may hand the customer their instance's import page, never carry
/// an archive. The link Bragnan makes from its public URL fits the contract, every platform the
/// contract names is one Bragnan reads, and the web app has the page.
#[test]
fn an_import_link_is_the_instances_own_page_and_carries_no_content() {
    let doc = read(&contracts().join("data-plane.openapi.json"));
    let op = &doc["paths"]["/instances/{instance_id}/imports"]["post"];
    assert_eq!(op["operationId"], "createImportLink");
    let bodies: Vec<&String> = op["requestBody"]["content"].as_object().unwrap().keys().collect();
    assert_eq!(
        bodies,
        ["application/json"],
        "no archive is uploaded through the contract"
    );
    let schema = read(&contracts().join("data-plane.schema.json"));
    let fields: Vec<&String> = schema["$defs"]["ImportLinkRequest"]["properties"]
        .as_object()
        .unwrap()
        .keys()
        .collect();
    assert_eq!(fields, ["method", "platform"]);
    assert_eq!(
        schema["$defs"]["ImportMethod"]["enum"],
        json!(["archive", "ssh"]),
        "the person uploads an archive or lets the instance fetch the folder over SSH (ADR-0057)"
    );
    let platforms = bragnan_agent::imports::PLATFORMS.map(|p| json!(p));
    assert_eq!(schema["$defs"]["ImportPlatform"]["enum"], json!(platforms));
    for public_url in ["https://ada.bragnan.example", "https://ada.bragnan.example/"] {
        let link = json!({
            "instance_id": Uuid::now_v7(),
            "url": bragnan_agent::imports::link(public_url),
            "platform": "claude_code",
        });
        assert_valid("data-plane", "ImportLink", &link);
        let ssh = json!({
            "instance_id": Uuid::now_v7(),
            "url": bragnan_agent::imports::link(public_url),
            "platform": "hermes",
            "ssh_url": bragnan_agent::imports::link_for(public_url, Some("ssh")),
        });
        assert_valid("data-plane", "ImportLink", &ssh);
        assert_eq!(
            ssh["ssh_url"], "https://ada.bragnan.example/import?method=ssh",
            "the page opens on the SSH tab"
        );
        assert_eq!(
            bragnan_agent::imports::link_for(public_url, Some("archive")),
            bragnan_agent::imports::link(public_url)
        );
    }
    assert!(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../apps/web/src/app/import/page.tsx")
            .exists(),
        "the web app serves /import"
    );
}

#[tokio::test]
async fn a_directory_entry_is_made_from_the_real_discovery_document_and_checked_against_it() {
    let db = fresh_db().await;
    let app = app(&db).await;
    let (s, _, body) = call(&app, get("/.well-known/bragnan")).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    let signed: Value = serde_json::from_str(&body).unwrap();
    let document = signed["document"].as_str().unwrap();
    let signature = signed["signature"].as_str().unwrap();
    let doc: Value = serde_json::from_str(document).unwrap();

    // What an app sends the directory after pairing.
    let entry = json!({
        "url": doc["url"],
        "instance_id": doc["instance_id"],
        "public_key": doc["public_key"],
        "fingerprint": doc["fingerprint"],
        "label": "Home",
    });
    assert_valid("directory", "NewInstanceEntry", &entry);

    // What an app does with an entry it reads back: check the instance proves the entry's key.
    let checked =
        verify_discovery(document, signature, entry["fingerprint"].as_str().unwrap()).expect("entry matches");
    assert_eq!(checked.url, entry["url"]);
    // A directory that swapped the key (or an instance that changed hands) is refused.
    let other = format!("SHA256:{}", "A".repeat(43));
    assert_valid("directory", "Fingerprint", &json!(other));
    assert!(verify_discovery(document, signature, &other).is_err());
}

#[tokio::test]
async fn health_the_data_plane_reports_comes_from_the_readiness_probe() {
    let db = fresh_db().await;
    let app = app(&db).await;
    let (s, _, body) = call(&app, get("/readyz")).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    let ready: Value = serde_json::from_str(&body).unwrap();
    let health = json!({
        "ready": ready["status"] == "ready",
        "database": ready["database"],
        "migrations": ready["migrations"],
        "checked_at": "2027-01-10T09:31:00Z",
    });
    assert_valid("data-plane", "Health", &health);
    assert_eq!(health["ready"], true);
    let (s, _, body) = call(&app, get("/healthz")).await;
    assert_eq!((s, body.contains("ok")), (StatusCode::OK, true));
}

#[tokio::test]
async fn a_usage_report_is_built_from_the_statistics_export_and_carries_no_names() {
    let db = fresh_db().await;
    let app = app(&db).await;
    let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(&db, time::Duration::minutes(5))
        .await
        .unwrap()
    else {
        panic!("token expected");
    };
    let (s, h, body) = call(
        &app,
        Request::post("/api/v1/setup/bootstrap")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({ "token": token.expose(), "email": "ada@example.test", "password": PASSWORD,
                        "display_name": "Ada Lovelace", "locale": "en", "timezone": "UTC" })
                .to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{body}");
    let cookie = |name: &str| {
        h.get_all(header::SET_COOKIE)
            .iter()
            .find_map(|v| {
                v.to_str()
                    .ok()?
                    .split(';')
                    .next()?
                    .strip_prefix(&format!("{name}="))
                    .map(str::to_owned)
            })
            .unwrap()
    };
    let (session, csrf) = (cookie("bragnan_session"), cookie("bragnan_csrf"));

    let pool = db.system();
    let (user, tenant, workspace, agent): (Uuid, Uuid, Uuid, Uuid) = sqlx::query_as(
        "SELECT u.id, u.tenant_id, m.workspace_id, a.id FROM users u
         JOIN memberships m ON m.user_id = u.id
         JOIN workspaces w ON w.id = m.workspace_id AND w.kind = 'personal'
         JOIN agents a ON a.owner_user_id = u.id",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let provider = Uuid::now_v7();
    sqlx::query("INSERT INTO model_providers (id, tenant_id, kind, label, created_by) VALUES ($1, $2, 'openai', 'Ada''s key', $3)")
        .bind(provider)
        .bind(tenant)
        .bind(user)
        .execute(pool)
        .await
        .unwrap();
    // (model, tokens in, tokens out, cached, cost in micros, estimated)
    let calls = [
        (
            "m-large",
            1_000_000_i64,
            100_000_i64,
            400_000_i64,
            Some(2_800_000_i64),
            false,
        ),
        ("m-large", 2_000, 1_000, 0, Some(300_000), true),
        ("m-small", 5_000, 2_000, 0, None, false),
    ];
    for (model, tin, tout, cached, cost, estimated) in calls {
        sqlx::query(
            "INSERT INTO usage_records (id, tenant_id, workspace_id, user_id, agent_id, provider_id, model,
                                        tokens_in, tokens_out, cached_tokens, estimated, cost_micros, currency)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, 'USD')",
        )
        .bind(Uuid::now_v7())
        .bind(tenant)
        .bind(workspace)
        .bind(user)
        .bind(agent)
        .bind(provider)
        .bind(model)
        .bind(tin)
        .bind(tout)
        .bind(cached)
        .bind(estimated)
        .bind(cost)
        .execute(pool)
        .await
        .unwrap();
    }

    let (s, _, body) = call(
        &app,
        Request::get("/api/v1/stats/export?format=json&everyone=true&days=30")
            .header(
                header::COOKIE,
                format!("bragnan_session={session}; bragnan_csrf={csrf}"),
            )
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    let rows: Vec<Value> = serde_json::from_str(&body).unwrap();
    assert!(!rows.is_empty());
    assert!(body.contains("Ada Lovelace"), "the export itself names people");

    // The data plane's mapping: per day and model, summed, every name dropped.
    let micros = |s: &str| s.replace('.', "").parse::<i64>().unwrap();
    let mut grouped: BTreeMap<(String, String), Value> = BTreeMap::new();
    for row in &rows {
        let key = (
            row["day"].as_str().unwrap().to_owned(),
            row["model"].as_str().unwrap().to_owned(),
        );
        let r = grouped.entry(key.clone()).or_insert_with(|| {
            json!({ "day": key.0, "model": key.1, "calls": 0, "tokens_in": 0, "tokens_out": 0, "cached_tokens": 0,
                    "reasoning_tokens": 0, "cost": 0, "currency": row["currency"], "unpriced_calls": 0, "estimated_calls": 0 })
        });
        for field in [
            "calls",
            "tokens_in",
            "tokens_out",
            "cached_tokens",
            "reasoning_tokens",
            "unpriced_calls",
            "estimated_calls",
        ] {
            r[field] = json!(r[field].as_i64().unwrap() + row[field].as_i64().unwrap());
        }
        r["cost"] = json!(r["cost"].as_i64().unwrap() + micros(row["cost"].as_str().unwrap()));
    }
    let records: Vec<Value> = grouped
        .into_values()
        .map(|mut r| {
            let m = r["cost"].as_i64().unwrap();
            r["cost"] = json!(format!("{}.{:06}", m / 1_000_000, m % 1_000_000));
            r
        })
        .collect();
    let today = time::OffsetDateTime::now_utc().date().to_string();
    let report = json!({
        "instance_id": Uuid::now_v7(),
        "billing": "byok",
        "period_start": today,
        "period_end": today,
        "generated_at": "2027-01-11T00:05:00Z",
        "records": records,
    });
    assert_valid("metering", "UsageReport", &report);
    let large = report["records"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["model"] == "m-large")
        .unwrap();
    assert_eq!(
        (
            large["calls"].as_i64(),
            large["cost"].as_str(),
            large["estimated_calls"].as_i64()
        ),
        (Some(2), Some("3.100000"), Some(1))
    );
    let small = report["records"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["model"] == "m-small")
        .unwrap();
    assert_eq!(small["unpriced_calls"], 1);
    let text = report.to_string();
    for name in ["Ada", "Nova", "Ada's key", "ada@example.test"] {
        assert!(!text.contains(name), "the report leaks {name}");
    }
    // A record that kept a name, as the export has it, is refused by the contract.
    let mut leaky = report.clone();
    leaky["records"][0]["person"] = rows[0]["person"].clone();
    assert!(!validator("metering", "UsageReport").is_valid(&leaky));
}

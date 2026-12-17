//! Statistics (H-004): totals, savings, estimated and unpriced calls, roll-up and retention,
//! budgets across the roll-up, who sees what, and safe exports.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::sqlx;
use bragnan_db::testing::fresh_db;
use bragnan_identity::bootstrap::{self, BootstrapState};
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

const PASSWORD: &str = "correct horse battery staple";

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, String) {
    let res = app.clone().oneshot(req).await.expect("response");
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = res.into_body().collect().await.expect("body").to_bytes();
    (status, headers, String::from_utf8_lossy(&bytes).into_owned())
}

fn cookies(headers: &HeaderMap) -> (String, String) {
    let get = |name: &str| {
        headers
            .get_all(header::SET_COOKIE)
            .iter()
            .find_map(|v| {
                let pair = v.to_str().ok()?.split(';').next()?;
                pair.strip_prefix(&format!("{name}="))
                    .filter(|v| !v.is_empty())
                    .map(str::to_owned)
            })
            .unwrap()
    };
    (get("bragnan_session"), get("bragnan_csrf"))
}

fn req(method: &str, uri: &str, who: &(String, String), body: Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .header(
            header::COOKIE,
            format!("bragnan_session={}; bragnan_csrf={}", who.0, who.1),
        )
        .header("x-csrf-token", &who.1)
        .body(if body.is_null() {
            Body::empty()
        } else {
            Body::from(body.to_string())
        })
        .unwrap()
}

fn public(uri: &str, body: Value) -> Request<Body> {
    Request::post(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

type Call = (Uuid, Uuid, Uuid, i32, i64, i64, i64, Option<i64>, bool);

fn get(uri: &str, who: &(String, String)) -> Request<Body> {
    req("GET", uri, who, Value::Null)
}

#[tokio::test]
async fn stats_totals_rollup_budgets_roles_and_exports() {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-stats-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&storage).unwrap();
    let cfg = Config::from_lookup(|k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        _ => None,
    })
    .expect("config");
    let envelope = bragnan_vault::Envelope::new(Arc::new(bragnan_vault::Keyring::from_key(1, [8u8; 32])));
    let app = router(AppState::new(cfg, db.clone(), envelope));

    let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(&db, time::Duration::minutes(5))
        .await
        .unwrap()
    else {
        panic!("token expected");
    };
    let (_, h, _) = call(
        &app,
        public(
            "/api/v1/setup/bootstrap",
            json!({ "token": token.expose(), "email": "ada@example.test", "password": PASSWORD,
                    "display_name": "Ada", "locale": "en", "timezone": "UTC" }),
        ),
    )
    .await;
    let ada = cookies(&h);
    let (_, _, inv) = call(
        &app,
        req(
            "POST",
            "/api/v1/invitations",
            &ada,
            json!({ "email": "bob@example.test" }),
        ),
    )
    .await;
    let inv: Value = serde_json::from_str(&inv).unwrap();
    let token = inv["link"]
        .as_str()
        .unwrap()
        .split("token=")
        .nth(1)
        .unwrap()
        .to_owned();
    let (s, h, body) = call(
        &app,
        public(
            "/api/v1/invitations/accept",
            json!({ "token": token, "display_name": "=Bob", "password": "another long passphrase",
                    "locale": "en", "timezone": "UTC" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{body}");
    let bob = cookies(&h);

    // Usage written straight into the database: one provider with a cached-input price.
    let pool = db.system();
    let ids = |name: &'static str| async move {
        sqlx::query_as::<_, (Uuid, Uuid, Uuid, Uuid)>(
            "SELECT u.id, u.tenant_id, m.workspace_id, a.id FROM users u
             JOIN memberships m ON m.user_id = u.id
             JOIN workspaces w ON w.id = m.workspace_id AND w.kind = 'personal'
             JOIN agents a ON a.owner_user_id = u.id
             WHERE u.display_name = $1",
        )
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap()
    };
    let (ada_id, tenant, ada_ws, ada_agent) = ids("Ada").await;
    let (bob_id, _, bob_ws, bob_agent) = ids("=Bob").await;
    let provider = Uuid::now_v7();
    sqlx::query("INSERT INTO model_providers (id, tenant_id, kind, label, created_by) VALUES ($1, $2, 'openai', 'Main', $3)")
        .bind(provider)
        .bind(tenant)
        .bind(ada_id)
        .execute(pool)
        .await
        .unwrap();
    let price = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO model_prices (id, tenant_id, provider_id, model, currency, input_per_mtok, output_per_mtok,
                                   cached_input_per_mtok, effective_from, created_by)
         VALUES ($1, $2, $3, 'm1', 'USD', 2000000, 8000000, 500000, now() - interval '400 days', $4)",
    )
    .bind(price)
    .bind(tenant)
    .bind(provider)
    .bind(ada_id)
    .execute(pool)
    .await
    .unwrap();
    // (who, workspace, agent, days ago, tokens in, tokens out, cached, cost, estimated)
    let calls: [Call; 5] = [
        (
            ada_id,
            ada_ws,
            ada_agent,
            0,
            1_000_000,
            100_000,
            400_000,
            Some(2_800_000),
            false,
        ),
        (
            ada_id,
            ada_ws,
            ada_agent,
            120,
            500_000,
            0,
            200_000,
            Some(1_000_000),
            false,
        ),
        (
            ada_id,
            ada_ws,
            ada_agent,
            10,
            1_000,
            1_000,
            0,
            Some(300_000),
            true,
        ),
        (ada_id, ada_ws, ada_agent, 5, 1_000, 1_000, 0, None, false),
        (bob_id, bob_ws, bob_agent, 0, 100, 100, 0, Some(700_000), false),
    ];
    for (user, ws, agent, ago, tin, tout, cached, cost, estimated) in calls {
        sqlx::query(
            "INSERT INTO usage_records (id, tenant_id, workspace_id, user_id, agent_id, provider_id, model,
                                        tokens_in, tokens_out, cached_tokens, estimated, cost_micros, currency,
                                        price_id, created_at)
             VALUES ($1, $2, $3, $4, $5, $6, 'm1', $7, $8, $9, $10, $11, 'USD', $12,
                     now() - make_interval(days => $13))",
        )
        .bind(Uuid::now_v7())
        .bind(tenant)
        .bind(ws)
        .bind(user)
        .bind(agent)
        .bind(provider)
        .bind(tin)
        .bind(tout)
        .bind(cached)
        .bind(estimated)
        .bind(cost)
        .bind(if cost.is_some() { Some(price) } else { None })
        .bind(ago)
        .execute(pool)
        .await
        .unwrap();
    }
    let budget = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO budgets (id, tenant_id, scope, user_id, period, limit_micros, created_by)
         VALUES ($1, $2, 'user', $3, 'total', 100000000, $3)",
    )
    .bind(budget)
    .bind(tenant)
    .bind(ada_id)
    .execute(pool)
    .await
    .unwrap();
    let spent = || async move {
        sqlx::query_scalar::<_, i64>("SELECT (budget_spent(b)).micros FROM budgets b WHERE id = $1")
            .bind(budget)
            .fetch_one(pool)
            .await
            .unwrap()
    };
    assert_eq!(spent().await, 4_100_000);

    let stats = |uri: String, who: (String, String)| {
        let app = app.clone();
        async move {
            let (s, _, body) = call(&app, get(&uri, &who)).await;
            assert_eq!(s, StatusCode::OK, "{body}");
            serde_json::from_str::<Value>(&body).unwrap()
        }
    };
    // Whom a limit applies to: Ada, who administers the instance, sees Bob's and it is not hers.
    sqlx::query(
        "INSERT INTO budgets (id, tenant_id, scope, user_id, period, limit_micros, created_by)
         VALUES ($1, $2, 'user', $3, 'total', 100000000, $3)",
    )
    .bind(Uuid::now_v7())
    .bind(tenant)
    .bind(bob_id)
    .execute(pool)
    .await
    .unwrap();
    let applies = |v: Value| -> Vec<bool> {
        let rows = v["budgets"].as_array().unwrap().iter();
        rows.map(|b| b["applies_to_you"].as_bool().unwrap()).collect()
    };
    let seen = applies(stats("/api/v1/budgets".into(), ada.clone()).await);
    assert_eq!(seen, [true, false]);
    let seen = applies(stats("/api/v1/budgets".into(), bob.clone()).await);
    assert_eq!(seen, [true], "nobody else's limits");
    let year = stats("/api/v1/stats?days=365".into(), ada.clone()).await;
    let t = &year["totals"];
    assert_eq!(t["calls"], 4, "only Ada's own calls");
    assert_eq!(t["cost_micros"], 4_100_000);
    assert_eq!(t["unpriced_calls"], 1);
    assert_eq!(t["estimated_calls"], 1);
    assert_eq!(t["estimated_cost_micros"], 300_000);
    // 400k + 200k cached tokens saved (2.0 - 0.5) per million each.
    assert_eq!(t["savings_micros"], 900_000);
    assert_eq!(year["days"].as_array().unwrap().len(), 365);
    assert!(year["detail_from"].is_null());
    assert_eq!(year["by_provider"][0]["label"], "Main");
    assert_eq!(year["by_agent"][0]["label"], "Ada");
    let month = stats("/api/v1/stats?days=30".into(), ada.clone()).await;
    assert_eq!(month["totals"]["calls"], 3);

    // Roll up everything older than 90 days: the old call becomes a daily row and is deleted.
    let moved = bragnan_agent::stats::rollup(&db, 90).await.unwrap();
    assert_eq!(moved, 1);
    assert_eq!(
        bragnan_agent::stats::rollup(&db, 90).await.unwrap(),
        0,
        "idempotent"
    );
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM usage_records")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(left, 4);
    let after = stats("/api/v1/stats?days=365".into(), ada.clone()).await;
    assert_eq!(after["totals"], year["totals"], "same totals across the roll-up");
    assert!(after["detail_from"].is_string());
    assert_eq!(
        spent().await,
        4_100_000,
        "total budgets still count rolled-up days"
    );

    // Everyone: administrators only.
    let all = stats("/api/v1/stats?days=30&everyone=true".into(), ada.clone()).await;
    assert_eq!(all["totals"]["calls"], 4);
    assert_eq!(all["by_user"].as_array().unwrap().len(), 2);
    let (s, _, _) = call(&app, get("/api/v1/stats?everyone=true", &bob)).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let own = stats("/api/v1/stats?days=7".into(), bob.clone()).await;
    assert_eq!(own["totals"]["calls"], 1);
    assert_eq!(own["totals"]["cost_micros"], 700_000);
    let (s, _, _) = call(&app, get("/api/v1/stats?days=0", &ada)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    // CSV export: one row per day/person/agent/model; names that look like formulas are defused.
    let (s, h, csv) = call(&app, get("/api/v1/stats/export?days=30&everyone=true", &ada)).await;
    assert_eq!(s, StatusCode::OK, "{csv}");
    assert!(h[header::CONTENT_TYPE].to_str().unwrap().starts_with("text/csv"));
    assert!(
        h[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .contains("bragnan-usage-")
    );
    let mut lines = csv.lines();
    assert!(
        lines
            .next()
            .unwrap()
            .starts_with("day,workspace,person,agent,provider,model,calls")
    );
    assert!(csv.contains(",'=Bob,"), "{csv}");
    assert!(csv.contains(",2.800000,USD,"), "{csv}");
    assert_eq!(csv.lines().count(), 1 + 4);
    let (s, _, json) = call(&app, get("/api/v1/stats/export?days=30&format=json", &bob)).await;
    assert_eq!(s, StatusCode::OK);
    let rows: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_eq!(rows[0]["person"], "=Bob", "JSON keeps the name as written");
    let (s, _, _) = call(&app, get("/api/v1/stats/export?format=xml", &ada)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

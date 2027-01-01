#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Creating images, videos and audio (ADR-0086), against PostgreSQL and a local service that
//! counts what it is asked for: what is created is stored, shown, billed once, and never made
//! twice.

mod common;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::State;
use axum::http::{Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router, routing::any};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bragnan_agent::media_jobs::{self, Status};
use bragnan_agent::media_routes;
use bragnan_agent::providers::{self, NewProvider};
use bragnan_agent::reliability::Reliability;
use bragnan_agent::routing::{self, Profile, RouteOwner};
use bragnan_agent::tools::media::{CREATE_AUDIO, CREATE_IMAGE, CREATE_VIDEO, MediaAccess};
use bragnan_agent::tools::{Registry, ToolCtx, ToolError, ToolOutput};
use bragnan_agent::usage::{self, NewPrice, Unit};
use bragnan_agent::{budgets, events, runs, steps};
use bragnan_core::config::Mode;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_files::{self as files, Limits, Stores, Upload};
use bragnan_providers::{ModelInfo, ModelUse, Task};
use bragnan_storage::stage::stage_bytes;
use common::{env, seed};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use zeroize::Zeroizing;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nnot much of a picture";
const MP4: &[u8] = b"\x00\x00\x00\x18ftypisom a very short film";
const LIMITS: Limits = Limits {
    default_quota: None,
    scanning: false,
};

/// What the service answers to a request, from its path and how many came before on that path.
type Script = fn(&str, usize, &str) -> Response;

#[derive(Clone)]
struct Service {
    script: Script,
    asked: Arc<Mutex<Vec<(String, String)>>>,
    base: String,
}

impl Service {
    fn hits(&self, path: &str) -> usize {
        let asked = self.asked.lock().unwrap();
        asked.iter().filter(|(p, _)| p.contains(path)).count()
    }

    fn body(&self, path: &str) -> String {
        let asked = self.asked.lock().unwrap();
        asked.iter().rfind(|(p, _)| p.contains(path)).unwrap().1.clone()
    }
}

async fn answer(State(s): State<Service>, _: Method, uri: Uri, body: String) -> Response {
    let path = uri.path().to_owned();
    let n = s.hits(&path);
    s.asked.lock().unwrap().push((path.clone(), body));
    (s.script)(&path, n, &s.base)
}

fn fail(status: u16, why: &str) -> Response {
    (
        StatusCode::from_u16(status).unwrap(),
        Json(json!({ "error": { "message": why } })),
    )
        .into_response()
}

/// `busy` fails for good, `picky` refuses what it is asked, the others make images; `zai` films.
fn ordinary(path: &str, n: usize, base: &str) -> Response {
    if path.ends_with("/images/generations") || path.ends_with("/images/edits") {
        if path.contains("/busy/") {
            return fail(503, "not now");
        }
        if path.contains("/picky/") {
            return fail(400, "this description is not allowed");
        }
        let image = json!({ "b64_json": STANDARD.encode(PNG) });
        return Json(json!({ "data": [image, image] })).into_response();
    }
    if path.ends_with("/videos/generations") {
        return Json(json!({ "id": "task-1", "task_status": "PROCESSING" })).into_response();
    }
    if path.contains("/async-result/") {
        if path.ends_with("/endless") || n < 2 {
            return Json(json!({ "task_status": "PROCESSING" })).into_response();
        }
        let url = format!("{base}/film.mp4");
        return Json(json!({ "task_status": "SUCCESS", "video_result": [{ "url": url }] })).into_response();
    }
    if path.ends_with("/film.mp4") {
        return MP4.into_response();
    }
    fail(404, "no such address")
}

struct World {
    db: Db,
    me: Scope,
    service: Service,
    stores: Arc<Stores>,
}

async fn world() -> World {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let service = Service {
        script: ordinary,
        asked: Arc::default(),
        base: format!("http://{}", listener.local_addr().unwrap()),
    };
    let app = Router::new()
        .route("/{*path}", any(answer))
        .with_state(service.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let db = fresh_db().await;
    let me = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    let dir = std::env::temp_dir().join(format!("bragnan-media-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&dir).unwrap();
    World {
        db,
        me,
        service,
        stores: Stores::new(env(), dir),
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.stores.local_root());
    }
}

impl World {
    /// A server of one's own that speaks OpenAI's language, with an image model.
    async fn server(&self, name: &str) -> Uuid {
        let mut tx = self.db.scoped(self.me).await.unwrap();
        let new = NewProvider {
            kind: "openai_compatible".into(),
            label: Some(name.into()),
            base_url: Some(format!("{}/{name}/v1", self.service.base)),
            shared: true,
            allow_private: true,
            ..Default::default()
        };
        let row = providers::create(&mut tx, &env(), self.me, Mode::Production, new)
            .await
            .unwrap();
        self.list(&mut tx, row.id, &["chat-model", "my-image-model"])
            .await;
        tx.commit().await.unwrap();
        row.id
    }

    /// A service that works on tasks, at the local address.
    async fn films(&self) -> Uuid {
        let mut tx = self.db.scoped(self.me).await.unwrap();
        let new = NewProvider {
            kind: "zai".into(),
            label: Some("Films".into()),
            api_key: Some(Zeroizing::new("key-0123456789".into())),
            ..Default::default()
        };
        let row = providers::create(&mut tx, &env(), self.me, Mode::Production, new)
            .await
            .unwrap();
        self.list(&mut tx, row.id, &["glm-5", "cogvideox-3"]).await;
        tx.commit().await.unwrap();
        sqlx::query("UPDATE model_providers SET base_url = $2, allow_private = true WHERE id = $1")
            .bind(row.id)
            .bind(format!("{}/zai", self.service.base))
            .execute(self.db.system())
            .await
            .unwrap();
        row.id
    }

    async fn list(&self, tx: &mut bragnan_db::Tx, id: Uuid, models: &[&str]) {
        let models: Vec<ModelInfo> = models
            .iter()
            .map(|m| ModelInfo {
                id: (*m).into(),
                display_name: None,
                context_window: None,
                uses: vec![],
                sees: None,
                ..ModelInfo::default()
            })
            .collect();
        providers::store_models(tx, id, &models).await.unwrap();
    }

    async fn routes(&self, wanted: ModelUse, models: &[(Uuid, &str)]) {
        let mut tx = self.db.scoped(self.me).await.unwrap();
        let models: Vec<_> = models.iter().map(|(id, m)| (*id, (*m).to_string())).collect();
        media_routes::set(&mut tx, self.me, RouteOwner::User, wanted, &models)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    fn registry(&self, mode: Mode, failover: bool) -> Registry {
        Registry::default().with_media(MediaAccess {
            stores: self.stores.clone(),
            limits: LIMITS,
            mode,
            reliability: Reliability {
                retries: 1,
                failover,
                first_wait: Duration::from_millis(1),
                ..Reliability::NONE
            },
            first_look: Duration::from_millis(5),
        })
    }

    /// A call of a request, with its own step.
    async fn ctx(&self, tool: &str) -> ToolCtx {
        let run = common::run_job(&self.db, self.me, "make something").await.run_id;
        let step = steps::tool_step(&self.db, self.me, run, "c1", "t", tool)
            .await
            .unwrap();
        ToolCtx {
            db: self.db.clone(),
            scope: self.me,
            run_id: run,
            step_id: step.id,
            idempotency_key: format!("{run}:c1"),
            cancel: CancellationToken::new(),
            embedder: None,
            envelope: env(),
            outside: false,
            plain: Default::default(),
        }
    }

    async fn call(&self, ctx: &ToolCtx, tool: &str, args: Value) -> Result<ToolOutput, ToolError> {
        let registry = self.registry(Mode::Production, true);
        registry.get(tool).unwrap().call(ctx.clone(), args).await
    }

    async fn created(&self, run: Uuid) -> Vec<Value> {
        let mut tx = self.db.scoped(self.me).await.unwrap();
        events::list_after(&mut tx, run, 0, 500)
            .await
            .unwrap()
            .into_iter()
            .filter(|e| e.kind == "media.created")
            .map(|e| e.payload)
            .collect()
    }

    /// What was counted: model, cost, unit and units.
    async fn counted(&self) -> Vec<(String, Option<i64>, Option<String>, Option<i64>)> {
        sqlx::query_as("SELECT model, cost_micros, unit, units FROM usage_records ORDER BY created_at")
            .fetch_all(self.db.system())
            .await
            .unwrap()
    }

    async fn held(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM budget_reservations")
            .fetch_one(self.db.system())
            .await
            .unwrap()
    }

    async fn price(&self, provider_id: Uuid, model: &str, unit: Unit, micros: i64) {
        let mut tx = self.db.scoped(self.me).await.unwrap();
        let price = NewPrice {
            provider_id,
            model: model.into(),
            input_per_mtok: 0,
            output_per_mtok: 0,
            cached_input_per_mtok: None,
            cache_write_per_mtok: None,
            per_unit: Some((unit, micros)),
            effective_from: None,
            note: None,
        };
        usage::add_price(&mut tx, self.me, price).await.unwrap();
        tx.commit().await.unwrap();
    }

    async fn job(&self, ctx: &ToolCtx) -> media_jobs::Job {
        let call = media_jobs::Call {
            db: &self.db,
            scope: self.me,
            run_id: ctx.run_id,
            key: &ctx.idempotency_key,
        };
        call.find().await.unwrap().unwrap()
    }
}

#[tokio::test]
async fn images_are_stored_shown_and_counted() {
    let w = world().await;
    let id = w.server("mine").await;
    w.price(id, "my-image-model", Unit::Image, 40_000).await;
    let ctx = w.ctx(CREATE_IMAGE).await;
    let args = json!({ "prompt": "a red boat", "count": 2, "name": "Boat" });

    let registry = w.registry(Mode::Production, true);
    let tool = registry.get(CREATE_IMAGE).unwrap();
    assert!(tool.refusal(&ctx, &args).await.is_none());
    let note = tool.approval_note(&ctx, &args).await.unwrap();
    assert_eq!(note, "mine makes it with my-image-model. About 0.08 USD.");

    let out = w.call(&ctx, CREATE_IMAGE, args).await.unwrap();
    assert_eq!(out.summary, "Created with my-image-model (mine): 2 images.");
    let shown = w.created(ctx.run_id).await;
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0]["use"], "image");
    let names: Vec<&Value> = shown[0]["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| &f["name"])
        .collect();
    assert_eq!(names, ["Boat 1.png", "Boat 2.png"]);

    // They are the person's own files, and the model gets what it needs to use them again.
    let file: Uuid = shown[0]["files"][0]["id"].as_str().unwrap().parse().unwrap();
    assert!(out.content.contains(&format!("/files/{file}")), "{}", out.content);
    let mut tx = w.db.scoped(w.me).await.unwrap();
    let f = files::get(&mut tx, file).await.unwrap();
    assert_eq!((f.mime.as_str(), f.size), ("image/png", PNG.len() as i64));
    tx.commit().await.unwrap();

    assert_eq!(
        w.counted().await,
        [(
            "my-image-model".into(),
            Some(80_000),
            Some("image".into()),
            Some(2)
        )]
    );
    assert_eq!(w.held().await, 0);
    assert_eq!(w.job(&ctx).await.status, Status::Done);
}

#[tokio::test]
async fn a_picture_of_the_persons_files_is_sent_and_nothing_else_is() {
    let w = world().await;
    w.server("mine").await;
    let save = async |name: &str, bytes: &[u8]| {
        let staged = stage_bytes(&w.stores.staging_dir(), bytes).await.unwrap();
        let up = Upload {
            name: name.into(),
            ..Default::default()
        };
        let f = files::store_upload(&w.db, &w.stores, w.me, &up, &staged, LIMITS).await;
        staged.discard().await;
        f.unwrap().id.to_string()
    };
    let photo = save("photo.png", PNG).await;
    let text = save("notes.txt", b"just words").await;

    let ctx = w.ctx(CREATE_IMAGE).await;
    let args = json!({ "prompt": "make it night", "from": [photo] });
    let registry = w.registry(Mode::Production, true);
    let note = registry
        .get(CREATE_IMAGE)
        .unwrap()
        .approval_note(&ctx, &args)
        .await;
    assert!(note.unwrap().contains("Sent to it: “photo.png”."));
    w.call(&ctx, CREATE_IMAGE, args).await.unwrap();
    assert!(
        w.service
            .body("/images/edits")
            .contains(&STANDARD.encode(PNG)[..20])
    );

    for wrong in [text, Uuid::now_v7().to_string()] {
        let ctx = w.ctx(CREATE_IMAGE).await;
        let r = w
            .call(&ctx, CREATE_IMAGE, json!({ "prompt": "x", "from": [wrong] }))
            .await;
        assert!(matches!(r, Err(ToolError::Invalid(_))), "{r:?}");
    }
    assert_eq!(w.service.hits("/images/"), 1);
}

#[tokio::test]
async fn a_service_that_fails_gives_way_and_one_that_refuses_does_not() {
    let w = world().await;
    let busy = w.server("busy").await;
    w.server("other").await;
    w.routes(ModelUse::Image, &[(busy, "my-image-model")]).await;

    let ctx = w.ctx(CREATE_IMAGE).await;
    let out = w
        .call(&ctx, CREATE_IMAGE, json!({ "prompt": "a boat" }))
        .await
        .unwrap();
    assert!(out.summary.contains("(other)"), "{}", out.summary);
    assert_eq!(w.service.hits("/busy/"), 2, "the call and one new attempt");
    // Only what was made is counted, and nothing stays held.
    assert_eq!(w.counted().await.len(), 1);
    assert_eq!(w.held().await, 0);

    // Going on with another service is the administrator's choice.
    let ctx = w.ctx(CREATE_IMAGE).await;
    let only = w.registry(Mode::Production, false);
    let r = only
        .get(CREATE_IMAGE)
        .unwrap()
        .call(ctx, json!({ "prompt": "a boat" }))
        .await;
    let Err(ToolError::Failed(why)) = r else {
        panic!("{r:?}")
    };
    assert!(why.starts_with("Nothing was created. busy"), "{why}");

    // A refused description is not shown around.
    let picky = w.server("picky").await;
    w.routes(ModelUse::Image, &[(picky, "my-image-model")]).await;
    let asked = w.service.hits("/other/");
    let ctx = w.ctx(CREATE_IMAGE).await;
    let r = w.call(&ctx, CREATE_IMAGE, json!({ "prompt": "a boat" })).await;
    let Err(ToolError::Failed(why)) = r else {
        panic!("{r:?}")
    };
    assert!(why.contains("this description is not allowed"), "{why}");
    assert_eq!(w.service.hits("/other/"), asked);
    assert_eq!(w.job(&ctx).await.status, Status::Failed);
}

#[tokio::test]
async fn a_video_is_followed_to_its_end_and_an_interrupted_one_is_not_made_twice() {
    let w = world().await;
    let films = w.films().await;
    w.price(films, "cogvideox-3", Unit::Second, 10_000).await;
    let args = json!({ "prompt": "waves", "seconds": 5, "name": "Waves" });
    let ctx = w.ctx(CREATE_VIDEO).await;
    let out = w.call(&ctx, CREATE_VIDEO, args.clone()).await.unwrap();
    assert_eq!(out.summary, "Created with cogvideox-3 (Films): a video.");
    assert_eq!(w.created(ctx.run_id).await[0]["files"][0]["name"], "Waves.mp4");
    assert_eq!(w.counted().await[0].1, Some(50_000));

    // Another worker takes over a task the first one left: it asks, it does not order again.
    let ctx = w.ctx(CREATE_VIDEO).await;
    let hold = match usage::reserve(&w.db, w.me, ctx.run_id, 1, 1).await.unwrap() {
        usage::Hold::Granted(id) => id,
        other => panic!("{other:?}"),
    };
    let call = media_jobs::Call {
        db: &w.db,
        scope: w.me,
        run_id: ctx.run_id,
        key: &ctx.idempotency_key,
    };
    call.sending(ModelUse::Video, Some(films), "cogvideox-3", hold)
        .await
        .unwrap();
    let registry = w.registry(Mode::Production, true);
    let tool = registry.get(CREATE_VIDEO).unwrap();
    // Asked, and no answer known: nobody can tell.
    assert_eq!(tool.reconcile(ctx.clone(), args.clone()).await.unwrap(), None);
    let task = Task {
        model: "cogvideox-3".into(),
        id: "task-2".into(),
        more: Value::Null,
    };
    call.working(&task).await.unwrap();
    let ordered = w.service.hits("/videos/generations");
    let out = tool.reconcile(ctx.clone(), args.clone()).await.unwrap().unwrap();
    assert_eq!(out.summary, "Created with cogvideox-3 (Films): a video.");
    assert_eq!(w.service.hits("/videos/generations"), ordered);
    assert_eq!(w.counted().await.len(), 2);
    assert_eq!(w.held().await, 0);

    // Interrupted after the end: the same answer, without asking anyone.
    let looked = w.service.hits("/async-result/");
    let again = tool.reconcile(ctx, args).await.unwrap().unwrap();
    assert_eq!(again.subject, out.subject);
    assert_eq!(w.service.hits("/async-result/"), looked);
}

#[tokio::test]
async fn stopping_the_request_stops_waiting_and_counts_what_was_ordered() {
    let w = world().await;
    let films = w.films().await;
    w.price(films, "cogvideox-3", Unit::Second, 10_000).await;
    let ctx = w.ctx(CREATE_VIDEO).await;
    let hold = match usage::reserve(&w.db, w.me, ctx.run_id, 1, 1).await.unwrap() {
        usage::Hold::Granted(id) => id,
        other => panic!("{other:?}"),
    };
    let call = media_jobs::Call {
        db: &w.db,
        scope: w.me,
        run_id: ctx.run_id,
        key: &ctx.idempotency_key,
    };
    call.sending(ModelUse::Video, Some(films), "cogvideox-3", hold)
        .await
        .unwrap();
    call.working(&Task {
        model: "cogvideox-3".into(),
        id: "endless".into(),
        more: Value::Null,
    })
    .await
    .unwrap();
    sqlx::query("UPDATE runs SET status = 'running', cancel_requested = true WHERE id = $1")
        .bind(ctx.run_id)
        .execute(w.db.system())
        .await
        .unwrap();
    let registry = w.registry(Mode::Production, true);
    let tool = registry.get(CREATE_VIDEO).unwrap();
    let r = tool
        .reconcile(ctx.clone(), json!({ "prompt": "waves", "seconds": 5 }))
        .await;
    let Err(ToolError::Failed(why)) = r else {
        panic!("{r:?}")
    };
    assert!(why.starts_with("Stopped by the person"), "{why}");
    assert_eq!(w.counted().await[0].1, Some(50_000));
    assert_eq!(w.held().await, 0);
    assert_eq!(w.job(&ctx).await.status, Status::Failed);
}

#[tokio::test]
async fn a_spending_limit_is_checked_before_the_service_is_asked() {
    let w = world().await;
    let id = w.server("mine").await;
    w.price(id, "my-image-model", Unit::Image, 40_000).await;
    let mut tx = w.db.scoped(w.me).await.unwrap();
    let budget = budgets::BudgetInput {
        scope: "user".into(),
        workspace_id: None,
        user_id: None,
        period: "day".into(),
        limit_micros: Some(100_000),
        limit_tokens: None,
        alert_percent: None,
        hard_stop: Some(true),
    };
    budgets::create(&mut tx, w.me, true, budget).await.unwrap();
    tx.commit().await.unwrap();
    let ctx = w.ctx(CREATE_IMAGE).await;
    let r = w
        .call(&ctx, CREATE_IMAGE, json!({ "prompt": "a boat", "count": 4 }))
        .await;
    let Err(ToolError::Failed(why)) = r else {
        panic!("{r:?}")
    };
    assert!(why.contains("spending limit"), "{why}");
    assert_eq!(w.service.hits("/images/"), 0);
    let ctx = w.ctx(CREATE_IMAGE).await;
    let r = w
        .call(&ctx, CREATE_IMAGE, json!({ "prompt": "a boat", "count": 2 }))
        .await;
    assert!(r.is_ok(), "{r:?}");
}

#[tokio::test]
async fn nothing_is_asked_when_nothing_can_make_it() {
    let w = world().await;
    let ctx = w.ctx(CREATE_AUDIO).await;
    let args = json!({ "kind": "music", "prompt": "slow jazz" });
    let registry = w.registry(Mode::Production, true);
    let tool = registry.get(CREATE_AUDIO).unwrap();
    let no = tool.refusal(&ctx, &args).await.unwrap();
    assert!(
        no.told.contains("No connected service makes music") && no.told.contains("request_feature `music`"),
        "{}",
        no.told
    );

    // The local and private profile keeps the request on the person's own servers.
    w.films().await;
    sqlx::query("UPDATE model_providers SET allow_private = false")
        .execute(w.db.system())
        .await
        .unwrap();
    let mut tx = w.db.scoped(w.me).await.unwrap();
    routing::set_user_profile(&mut tx, w.me, Some(Profile::LocalPrivate))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let ctx = w.ctx(CREATE_VIDEO).await;
    let tool = registry.get(CREATE_VIDEO).unwrap();
    let no = tool.refusal(&ctx, &json!({ "prompt": "waves" })).await.unwrap();
    assert!(no.told.contains("Private"), "{}", no.told);
    assert!(
        w.call(&ctx, CREATE_VIDEO, json!({ "prompt": "waves" }))
            .await
            .is_err()
    );
    let own = w.server("mine").await;
    let mut tx = w.db.scoped(w.me).await.unwrap();
    let run = runs::get(&mut tx, ctx.run_id).await.unwrap();
    let makers = media_routes::makers(&mut tx, w.me, run.workspace_id, ModelUse::Image)
        .await
        .unwrap();
    assert_eq!(makers.first[0].provider.id, own);
    tx.commit().await.unwrap();

    // Outside production, the offline model makes something without any service.
    let offline = w.registry(Mode::Test, true);
    sqlx::query("DELETE FROM model_providers")
        .execute(w.db.system())
        .await
        .unwrap();
    for (tool, args) in [
        (CREATE_IMAGE, json!({ "prompt": "a boat" })),
        (CREATE_VIDEO, json!({ "prompt": "waves" })),
        (CREATE_AUDIO, json!({ "kind": "speech", "prompt": "Hello" })),
    ] {
        let mut tx = w.db.scoped(w.me).await.unwrap();
        routing::set_user_profile(&mut tx, w.me, None).await.unwrap();
        tx.commit().await.unwrap();
        let ctx = w.ctx(tool).await;
        let out = offline.get(tool).unwrap().call(ctx, args).await;
        assert!(out.is_ok(), "{tool}: {out:?}");
    }
}

#[tokio::test]
async fn own_models_come_before_the_spaces_and_each_must_make_it() {
    let w = world().await;
    let (a, b) = (w.server("a").await, w.server("b").await);
    let films = w.films().await;
    let bob = seed(&w.db, w.me.tenant_id, "bob@example.test", false).await;
    let ctx = w.ctx(CREATE_IMAGE).await;
    let mut tx = w.db.scoped(w.me).await.unwrap();
    let ws = runs::get(&mut tx, ctx.run_id).await.unwrap().workspace_id;
    let model = |id: Uuid, m: &str| vec![(id, m.to_owned())];
    let first = async |tx: &mut bragnan_db::Tx| {
        let m = media_routes::makers(tx, w.me, ws, ModelUse::Image).await.unwrap();
        (m.first[0].provider.id, m.first[0].model.clone())
    };
    // Without a choice: the first connected one, with a model that makes images.
    assert_eq!(first(&mut tx).await, (a, "my-image-model".into()));
    let space = RouteOwner::Workspace(ws);
    media_routes::set(&mut tx, w.me, space, ModelUse::Image, &model(b, "theirs"))
        .await
        .unwrap();
    assert_eq!(first(&mut tx).await, (b, "theirs".into()));
    media_routes::set(
        &mut tx,
        w.me,
        RouteOwner::User,
        ModelUse::Image,
        &model(a, "mine"),
    )
    .await
    .unwrap();
    assert_eq!(first(&mut tx).await, (a, "mine".into()));
    media_routes::set(&mut tx, w.me, RouteOwner::User, ModelUse::Image, &[])
        .await
        .unwrap();
    assert_eq!(first(&mut tx).await, (b, "theirs".into()));

    let code = |r: Result<(), bragnan_core::Error>| r.unwrap_err().fields[0].code.clone();
    let mut twice = model(a, "x");
    twice.extend(model(a, "x"));
    let cases = HashMap::from([
        ("cannot_make", (ModelUse::Music, model(films, "cogvideox-3"))),
        ("duplicate", (ModelUse::Image, twice)),
        ("invalid", (ModelUse::Chat, model(a, "x"))),
    ]);
    for (expected, (wanted, models)) in cases {
        let r = media_routes::set(&mut tx, w.me, RouteOwner::User, wanted, &models).await;
        assert_eq!(code(r), expected);
    }
    tx.commit().await.unwrap();

    // Somebody else's space is not theirs to set.
    let mut tx = w.db.scoped(bob).await.unwrap();
    let r = media_routes::set(&mut tx, bob, space, ModelUse::Image, &model(b, "x")).await;
    assert!(r.is_err());
    assert!(media_routes::list(&mut tx).await.unwrap().is_empty());
}

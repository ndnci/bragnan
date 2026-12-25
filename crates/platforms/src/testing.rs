//! Fake platforms for tests (feature `testing`): the few endpoints Bragnan calls, with the
//! requests, answers and refusals read in each platform's source (the versions are in each
//! client). They record what they receive. Never use them outside tests.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex, MutexGuard};

use axum::{
    Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, Method, StatusCode, Uri},
    response::{IntoResponse, Response},
};
use bragnan_core::platform::Platform;
use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

pub const TOKEN: &str = "7|the-good-token-of-the-tests-k9Qx";
pub const RESOURCE: &str = "h8s4kc0w9k0w";
pub const APP_NAME: &str = "bragnan-web-a1b2c3";
/// A secret among the variables of the fake Dokploy and Coolify: it must come back unchanged.
pub const ENVIRONMENT: &str = "BRAGNAN_PUBLIC_URL=https://bragnan.example.org\nBRAGNAN_VERSION=0.2.0\nCOMPOSE_PROFILES=\nBRAGNAN_MASTER_KEY=c2VjcmV0IQ==\n# kept\n";

#[derive(Debug, Clone)]
pub struct Received {
    pub method: String,
    /// Path and query.
    pub path: String,
    pub body: Value,
}

pub struct Shared {
    pub received: Vec<Received>,
    /// The environment as `NAME=value` lines (Coolify, Dokploy).
    pub env: String,
    /// `(service id, image)` (OpenShip).
    pub images: Vec<(String, String)>,
    /// What the platform says of the deployment, in its own words.
    pub status: String,
    /// Deployments asked for.
    pub deployments: usize,
    /// Coolify's API is turned off.
    pub api_disabled: bool,
    /// The token may read but not change.
    pub read_only: bool,
    /// The token may change variables but not deploy.
    pub no_deploy: bool,
    /// Dokploy: the variables are not written for Compose.
    pub no_env_file: bool,
    /// The domains of the web service, as `(id, host)` (Coolify, Dokploy).
    pub domains: Vec<(String, String)>,
}

#[derive(Clone)]
pub struct Fake {
    /// `http://127.0.0.1:<port>`
    pub address: String,
    platform: Platform,
    shared: Arc<Mutex<Shared>>,
}

impl Fake {
    pub async fn start(platform: Platform) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let fake = Self {
            address: format!("http://{}", listener.local_addr().unwrap()),
            platform,
            shared: Arc::new(Mutex::new(Shared {
                received: Vec::new(),
                env: ENVIRONMENT.into(),
                images: vec![
                    ("svc_db".into(), "pgvector/pgvector:0.8.7-pg17".into()),
                    ("svc_api".into(), "ghcr.io/owner/bragnan-server:0.2.0".into()),
                    ("svc_worker".into(), "ghcr.io/owner/bragnan-server:0.2.0".into()),
                    ("svc_web".into(), "ghcr.io/owner/bragnan-web:0.2.0".into()),
                ],
                status: String::new(),
                deployments: 0,
                api_disabled: false,
                read_only: false,
                no_deploy: false,
                no_env_file: false,
                domains: vec![("dom_1".into(), "bragnan.example.org".into())],
            })),
        };
        let app = Router::new().fallback(answer).with_state(fake.clone());
        tokio::spawn(async move { axum::serve(listener, app).await });
        fake
    }

    pub fn shared(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap()
    }

    /// The requests that changed something, as `METHOD path`.
    pub fn changes(&self) -> Vec<String> {
        self.shared()
            .received
            .iter()
            .filter(|r| r.method != "GET" && r.body["data"] != json!([]))
            .map(|r| format!("{} {}", r.method, r.path))
            .collect()
    }
}

fn reply(status: u16, body: Value) -> Response {
    (StatusCode::from_u16(status).unwrap(), axum::Json(body)).into_response()
}

async fn answer(
    State(fake): State<Fake>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let path = uri.path_and_query().unwrap().to_string();
    let mut s = fake.shared();
    s.received.push(Received {
        method: method.to_string(),
        path: path.clone(),
        body: body.clone(),
    });
    let header = |n: &str| headers.get(n).and_then(|v| v.to_str().ok()).unwrap_or_default();
    let good = match fake.platform {
        Platform::Dokploy => header("x-api-key") == TOKEN,
        _ => header("authorization") == format!("Bearer {TOKEN}"),
    };
    let request = format!("{method} {path}");
    match fake.platform {
        Platform::Coolify => coolify(&mut s, good, &request, &body),
        Platform::Dokploy => dokploy(&mut s, good, &request, &body),
        Platform::Openship => openship(&mut s, good, &request, &body),
    }
}

fn set_line(env: &str, key: &str, value: &str) -> String {
    let mut lines: Vec<String> = env
        .lines()
        .filter(|l| !l.starts_with(&format!("{key}=")))
        .map(str::to_owned)
        .collect();
    lines.push(format!("{key}={value}"));
    lines.join("\n") + "\n"
}

fn coolify(s: &mut Shared, good: bool, request: &str, body: &Value) -> Response {
    if s.api_disabled {
        return reply(403, json!({ "success": false, "message": "API is disabled." }));
    }
    if !good {
        return reply(401, json!({ "message": "Unauthenticated." }));
    }
    let missing = |p: &str| {
        reply(
            403,
            json!({ "message": format!("Missing required permissions: {p}") }),
        )
    };
    let service = format!("/api/v1/services/{RESOURCE}");
    if request == format!("GET {service}") {
        return reply(
            200,
            json!({ "uuid": RESOURCE, "name": "bragnan", "status": s.status }),
        );
    }
    if request == format!("GET {service}/envs") {
        // Without read:sensitive, the values are left out.
        return reply(
            200,
            json!([{ "uuid": "e1", "key": "BRAGNAN_VERSION", "is_literal": false }]),
        );
    }
    if request == format!("PATCH {service}/envs/bulk") {
        if s.read_only {
            return missing("write");
        }
        let data = body["data"].as_array().cloned().unwrap_or_default();
        if data.is_empty() {
            return reply(400, json!({ "message": "Bulk data is required." }));
        }
        for v in &data {
            s.env = set_line(&s.env, v["key"].as_str().unwrap(), v["value"].as_str().unwrap());
        }
        return reply(201, json!([]));
    }
    // Domains of the service's web app (v4.0.0-beta.461 and later): the list is replaced.
    if request == format!("PATCH {service}") {
        if s.read_only {
            return missing("write");
        }
        let Some([web]) = body["urls"].as_array().map(Vec::as_slice) else {
            return reply(422, json!({ "message": "Validation failed." }));
        };
        if web["name"] != "web" || body.as_object().unwrap().keys().any(|k| k != "urls") {
            return reply(422, json!({ "message": "This field is not allowed." }));
        }
        let hosts: Vec<String> = web["url"]
            .as_str()
            .unwrap_or_default()
            .split(',')
            .map(|u| u.strip_prefix("https://").expect("full https URLs").to_owned())
            .collect();
        s.domains = hosts
            .iter()
            .enumerate()
            .map(|(i, h)| (format!("dom_{i}"), h.clone()))
            .collect();
        // Coolify makes SERVICE_URL_WEB from the first one.
        let url = format!("BRAGNAN_PUBLIC_URL=https://{}", hosts[0]);
        if !s.env.lines().any(|l| l == url) {
            s.env = set_line(&s.env, "BRAGNAN_PUBLIC_URL", &url["BRAGNAN_PUBLIC_URL=".len()..]);
        }
        return reply(200, json!({ "uuid": RESOURCE, "domains": hosts }));
    }
    if request == "GET /api/v1/deploy" {
        if s.read_only || s.no_deploy {
            return missing("deploy");
        }
        return reply(405, json!({ "message": "Use POST." }));
    }
    if request == format!("POST {service}/restart?latest=false") {
        if s.read_only || s.no_deploy {
            return missing("deploy");
        }
        s.deployments += 1;
        return reply(200, json!({ "message": "Service restarting request queued." }));
    }
    reply(404, json!({ "message": "Service not found." }))
}

fn dokploy(s: &mut Shared, good: bool, request: &str, body: &Value) -> Response {
    if !good {
        return reply(401, json!({ "message": "Unauthorized" }));
    }
    let denied = || {
        reply(
            401,
            json!({ "message": "You are not authorized to access this service", "code": "UNAUTHORIZED" }),
        )
    };
    let ours = format!("composeId={RESOURCE}");
    match request {
        r if r.starts_with("GET /api/compose.search?") => reply(
            200,
            json!({ "items": [
                { "composeId": "other1", "name": "Copy", "appName": format!("{APP_NAME}-copy"), "composeStatus": "done" },
                { "composeId": RESOURCE, "name": "Bragnan", "appName": APP_NAME, "composeStatus": "done" },
            ], "total": 2 }),
        ),
        r if r == format!("GET /api/compose.one?{ours}") => reply(
            200,
            json!({ "composeId": RESOURCE, "name": "Bragnan", "appName": APP_NAME, "env": s.env,
                    "createEnvFile": !s.no_env_file, "composeType": "docker-compose", "composeStatus": "done" }),
        ),
        r if r.starts_with("GET /api/compose.one?") => denied(),
        "POST /api/compose.saveEnvironment" if body["composeId"] == RESOURCE => {
            if s.read_only {
                return denied();
            }
            s.env = body["env"].as_str().unwrap().to_owned();
            reply(200, json!(true))
        }
        "POST /api/compose.redeploy" if body["composeId"] == RESOURCE => {
            if s.read_only || s.no_deploy {
                return denied();
            }
            s.deployments += 1;
            reply(
                200,
                json!({ "success": true, "message": "Redeployment queued", "composeId": RESOURCE }),
            )
        }
        r if r == format!("GET /api/domain.byComposeId?{ours}") => {
            let list: Vec<Value> = s
                .domains
                .iter()
                .map(|(id, host)| {
                    json!({ "domainId": id, "host": host, "port": 3000, "https": true,
                    "serviceName": "web", "domainType": "compose", "composeId": RESOURCE })
                })
                .chain(std::iter::once(
                    json!({ "domainId": "dom_other", "host": "other.example.org",
                    "serviceName": "api", "domainType": "compose", "composeId": RESOURCE }),
                ))
                .collect();
            reply(200, json!(list))
        }
        "POST /api/domain.create" if body["composeId"] == RESOURCE => {
            if s.read_only {
                return denied();
            }
            let ok = body["https"] == true
                && body["certificateType"] == "letsencrypt"
                && body["serviceName"] == "web"
                && body["domainType"] == "compose"
                && body["port"] == 3000;
            if !ok {
                return reply(400, json!({ "message": "Invalid input", "code": "BAD_REQUEST" }));
            }
            let id = format!("dom_{}", s.domains.len() + 10);
            s.domains
                .push((id.clone(), body["host"].as_str().unwrap().to_owned()));
            reply(
                200,
                json!({ "domainId": id, "host": body["host"], "certificateConflicts": [] }),
            )
        }
        "POST /api/domain.delete" => {
            let id = body["domainId"].as_str().unwrap_or_default();
            let before = s.domains.len();
            s.domains.retain(|(i, _)| i != id);
            if s.domains.len() == before {
                return reply(404, json!({ "message": "Domain not found", "code": "NOT_FOUND" }));
            }
            reply(200, json!({ "domainId": id }))
        }
        r if r == format!("GET /api/deployment.allByCompose?{ours}") => {
            let at = |t: OffsetDateTime| t.format(&Rfc3339).unwrap();
            let now = OffsetDateTime::now_utc();
            let mut list = vec![json!({ "deploymentId": "old", "status": "error",
                "createdAt": at(now - time::Duration::days(2)) })];
            if s.deployments > 0 && !s.status.is_empty() {
                list.insert(
                    0,
                    json!({ "deploymentId": "new", "status": s.status, "createdAt": at(now) }),
                );
            }
            reply(200, json!(list))
        }
        _ => reply(404, json!({ "message": "Not found", "code": "NOT_FOUND" })),
    }
}

fn openship(s: &mut Shared, good: bool, request: &str, body: &Value) -> Response {
    if !good {
        return reply(
            401,
            json!({ "error": "Invalid or expired token", "code": "INVALID_TOKEN" }),
        );
    }
    let read_only = || {
        reply(
            403,
            json!({ "error": "This token is read-only", "code": "TOKEN_READ_ONLY" }),
        )
    };
    let project = format!("/api/projects/{RESOURCE}");
    let service = format!("PATCH {project}/services/");
    if request == "GET /api/projects?perPage=100" {
        return reply(
            200,
            json!({ "data": [{ "id": "proj_blog", "name": "Blog" }, { "id": RESOURCE, "name": "Bragnan" }],
                    "total": 2, "page": 1, "perPage": 100 }),
        );
    }
    if request == "GET /api/projects/proj_blog/services" {
        return reply(
            200,
            json!({ "success": true, "services": [{ "id": "svc_x", "name": "blog", "image": "ghost:6" }] }),
        );
    }
    if request == format!("GET {project}") {
        return reply(200, json!({ "data": { "id": RESOURCE, "name": "Bragnan" } }));
    }
    if request == format!("GET {project}/services") {
        let services: Vec<Value> = s
            .images
            .iter()
            .map(|(id, image)| json!({ "id": id, "name": id, "image": image }))
            .collect();
        return reply(200, json!({ "success": true, "services": services }));
    }
    if let Some(id) = request.strip_prefix(&service) {
        if s.read_only {
            return read_only();
        }
        let image = body["image"].as_str().unwrap().to_owned();
        if let Some(entry) = s.images.iter_mut().find(|(i, _)| i == id) {
            entry.1 = image;
            return reply(200, json!({ "success": true, "service": { "id": id } }));
        }
    }
    if request == "POST /api/deployments" && body["projectId"] == RESOURCE {
        if s.read_only || s.no_deploy {
            return read_only();
        }
        s.deployments += 1;
        return reply(
            202,
            json!({ "data": { "deployment_id": "dep_1", "project_id": RESOURCE } }),
        );
    }
    if request == "GET /api/deployments/dep_1/build" {
        let status = if s.status.is_empty() { "queued" } else { &s.status };
        return reply(
            200,
            json!({ "status": status, "deploymentStatus": status, "errorMessage": null }),
        );
    }
    reply(404, json!({ "error": "Not found", "code": "NOT_FOUND" }))
}

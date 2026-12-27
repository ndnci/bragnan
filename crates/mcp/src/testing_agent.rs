//! An agent outside Bragnan for tests (feature `testing`): it plans trips over A2A 1.0, by JSON-RPC or REST, and
//! requires a bearer token for everything but its card. What a message holds decides what comes of it: `hello` is
//! answered at once, `ask` makes it ask for a day, `slow` takes two looks, `never` does not end, `fail` fails;
//! anything else is a task that ends at once. Never use it outside tests.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::{Value, json};

#[derive(Default)]
struct Shared {
    token: String,
    rest: bool,
    /// Where its card says that it answers.
    at: String,
    about: String,
    /// The messages it was given.
    messages: Vec<Value>,
    /// Its tasks: what they are about, and how many times they were looked at.
    tasks: HashMap<String, (String, u32)>,
    stopped: Vec<String>,
}

type Said = (StatusCode, Json<Value>);

#[derive(Clone)]
pub struct FakeAgent {
    /// Its site, `http://127.0.0.1:<port>`, which is also the origin to allow.
    pub url: String,
    shared: Arc<Mutex<Shared>>,
}

impl FakeAgent {
    /// The messages received, whole.
    pub fn messages(&self) -> Vec<Value> {
        self.shared.lock().unwrap().messages.clone()
    }

    /// The tasks it was told to stop.
    pub fn stopped(&self) -> Vec<String> {
        self.shared.lock().unwrap().stopped.clone()
    }

    /// Its card says another address from now on.
    pub fn answers_at(&self, url: &str) {
        self.shared.lock().unwrap().at = url.to_owned();
    }

    /// Its card says that it does something else from now on.
    pub fn is_about(&self, about: &str) {
        self.shared.lock().unwrap().about = about.to_owned();
    }
}

/// Over JSON-RPC.
pub async fn start(token: &str) -> FakeAgent {
    serve(token, false).await
}

/// Over REST.
pub async fn start_rest(token: &str) -> FakeAgent {
    serve(token, true).await
}

async fn serve(token: &str, rest: bool) -> FakeAgent {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let shared = Arc::new(Mutex::new(Shared {
        token: token.to_owned(),
        rest,
        at: format!("{url}/a2a"),
        about: "Plans trips.".to_owned(),
        ..Shared::default()
    }));
    let app = Router::new()
        .route("/.well-known/agent-card.json", get(card))
        .route("/a2a", post(rpc))
        .route("/a2a/message:send", post(rest_send))
        .route("/a2a/tasks/{id}", get(rest_look).post(rest_stop))
        .with_state(shared.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    FakeAgent { url, shared }
}

async fn card(State(shared): State<Arc<Mutex<Shared>>>) -> Response {
    let s = shared.lock().unwrap();
    let binding = if s.rest { "HTTP+JSON" } else { "JSONRPC" };
    Json(json!({
        "name": "Route planner", "description": s.about, "version": "2.1",
        "supportedInterfaces": [
            { "url": "https://grpc.example.org", "protocolBinding": "GRPC", "protocolVersion": "1.0" },
            { "url": s.at, "protocolBinding": binding, "protocolVersion": "1.0" },
        ],
        "capabilities": { "streaming": false },
        "defaultInputModes": ["text/plain"], "defaultOutputModes": ["text/plain"],
        "skills": [{ "id": "routes", "name": "Routes", "description": "By train or by road", "tags": ["travel"] }],
    }))
    .into_response()
}

/// Whether a request may be read at all.
fn refused(s: &Shared, headers: &HeaderMap) -> Option<Said> {
    let is = |name: &str| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
    };
    if is(header::AUTHORIZATION.as_str()) != format!("Bearer {}", s.token) {
        return Some((StatusCode::UNAUTHORIZED, Json(json!({}))));
    }
    (is("a2a-version") != "1.0").then(|| {
        let error = json!({ "code": -32009, "message": "Version not supported" });
        (
            StatusCode::BAD_REQUEST,
            Json(json!({ "jsonrpc": "2.0", "id": 1, "error": error })),
        )
    })
}

fn not_found() -> Value {
    json!({ "code": -32001, "message": "Task not found" })
}

fn send(s: &mut Shared, params: &Value) -> Result<Value, Value> {
    let message = &params["message"];
    s.messages.push(message.clone());
    if params["configuration"]["returnImmediately"] != true {
        return Err(json!({ "code": -32602, "message": "This test wants an answer at once" }));
    }
    let text = message["parts"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    if text.contains("hello") {
        return Ok(json!({ "message": {
            "messageId": "m1", "contextId": "c1", "role": "ROLE_AGENT", "parts": [{ "text": "Hello to you." }],
        } }));
    }
    let id = match message["taskId"].as_str() {
        Some(id) if s.tasks.contains_key(id) => id.to_owned(),
        Some(_) => return Err(not_found()),
        None => format!("task-{}", s.tasks.len() + 1),
    };
    s.tasks.insert(id.clone(), (text, 0));
    Ok(json!({ "task": task(s, &id) }))
}

fn task(s: &Shared, id: &str) -> Value {
    let (text, looks) = &s.tasks[id];
    let state = if s.stopped.iter().any(|t| t == id) {
        "CANCELED"
    } else if text.contains("never") || (text.contains("slow") && *looks < 2) {
        "WORKING"
    } else if text.contains("ask") {
        "INPUT_REQUIRED"
    } else if text.contains("fail") {
        "FAILED"
    } else {
        "COMPLETED"
    };
    let mut task =
        json!({ "id": id, "contextId": "c1", "status": { "state": format!("TASK_STATE_{state}") } });
    let says = |words: &str| json!({ "messageId": "m2", "role": "ROLE_AGENT", "parts": [{ "text": words }] });
    match state {
        "COMPLETED" => {
            task["artifacts"] =
                json!([{ "artifactId": "a1", "parts": [{ "text": format!("Planned: {text}") }] }]);
        }
        "INPUT_REQUIRED" => task["status"]["message"] = says("Which day?"),
        "FAILED" => task["status"]["message"] = says("No train runs."),
        _ => {}
    }
    task
}

fn look(s: &mut Shared, id: &str) -> Result<Value, Value> {
    s.tasks.get_mut(id).ok_or_else(not_found)?.1 += 1;
    Ok(task(s, id))
}

fn stop(s: &mut Shared, id: &str) -> Result<Value, Value> {
    if !s.tasks.contains_key(id) {
        return Err(not_found());
    }
    s.stopped.push(id.to_owned());
    Ok(task(s, id))
}

async fn rpc(State(shared): State<Arc<Mutex<Shared>>>, headers: HeaderMap, Json(body): Json<Value>) -> Said {
    let mut s = shared.lock().unwrap();
    if let Some(no) = refused(&s, &headers) {
        return no;
    }
    let params = &body["params"];
    let id = params["id"].as_str().unwrap_or_default();
    let done = match body["method"].as_str().unwrap_or_default() {
        "SendMessage" => send(&mut s, params),
        "GetTask" => look(&mut s, id),
        "CancelTask" => stop(&mut s, id),
        _ => Err(json!({ "code": -32601, "message": "Method not found" })),
    };
    let mut reply = json!({ "jsonrpc": "2.0", "id": body["id"] });
    match done {
        Ok(result) => reply["result"] = result,
        Err(error) => reply["error"] = error,
    }
    (StatusCode::OK, Json(reply))
}

fn rest(done: Result<Value, Value>) -> Said {
    match done {
        Ok(result) => (StatusCode::OK, Json(result)),
        Err(error) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": { "code": 404, "status": "NOT_FOUND", "message": error["message"] } })),
        ),
    }
}

async fn rest_send(
    State(shared): State<Arc<Mutex<Shared>>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Said {
    let mut s = shared.lock().unwrap();
    refused(&s, &headers).unwrap_or_else(|| rest(send(&mut s, &body)))
}

async fn rest_look(
    State(shared): State<Arc<Mutex<Shared>>>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Said {
    let mut s = shared.lock().unwrap();
    refused(&s, &headers).unwrap_or_else(|| rest(look(&mut s, &id)))
}

/// `POST /tasks/{id}:cancel`.
async fn rest_stop(
    State(shared): State<Arc<Mutex<Shared>>>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Said {
    let mut s = shared.lock().unwrap();
    let Some(id) = id.strip_suffix(":cancel") else {
        return (StatusCode::NOT_FOUND, Json(json!({})));
    };
    refused(&s, &headers).unwrap_or_else(|| rest(stop(&mut s, id)))
}

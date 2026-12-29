//! Bragnan behind an address that speaks like OpenAI's (`/chat/completions`, `/models`): a program made for a model
//! talks to the person's assistant, with their API token. Off until an administrator turns it on (`openai_api`,
//! ADR-0157).
//!
//! A message is a request like any other: the person's model, their limits, their approvals, their Activity. Such
//! a program sends the whole conversation again each time; what the person wrote before finds the conversation it
//! goes on with, and a conversation Bragnan does not know is given to it once, with its first message.

use std::convert::Infallible;
use std::time::Duration;

use axum::{
    Json,
    body::Bytes,
    extract::State,
    http::{HeaderName, StatusCode, header},
    response::{
        IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
};
use bragnan_agent::{
    events,
    hub::HubMessage,
    runs::{self, Run, StartRun},
};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Scope, db_err, sqlx};
use bragnan_notify::text::texts;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::broadcast::error::RecvError;
use uuid::Uuid;

use crate::{auth::Authed, error::ApiError, state::AppState};

/// The only model there is: which one really answers is the person's choice, in Bragnan.
pub const MODEL: &str = "bragnan";
/// Read again now and then, for an event the hub missed.
const POLL: Duration = Duration::from_secs(15);
/// How many events are read at once.
const BATCH: usize = 500;
/// How long an answer is waited for. The request itself goes on.
const LONGEST: Duration = Duration::from_secs(60 * 60);

/// An error the way these programs read them.
pub struct Refused(StatusCode, Value);

impl Refused {
    fn new(status: StatusCode, kind: &str, code: Option<&str>, message: &str) -> Self {
        Self(
            status,
            json!({ "error": { "message": message, "type": kind, "param": null, "code": code } }),
        )
    }

    fn bad(message: &str) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "invalid_request_error", None, message)
    }
}

impl From<Error> for Refused {
    fn from(e: Error) -> Self {
        let status = StatusCode::from_u16(e.kind.http_status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let kind = match e.kind {
            ErrorKind::Internal | ErrorKind::Unavailable => {
                tracing::error!(error = %e, "request failed");
                "server_error"
            }
            _ => "invalid_request_error",
        };
        let field = e.fields.first().map(|f| format!("{}: {}", f.field, f.code));
        let message = match field {
            Some(f) => format!("{} ({f})", e.message),
            None => e.message.clone(),
        };
        Self::new(status, kind, Some(e.kind.code()), &message)
    }
}

impl IntoResponse for Refused {
    fn into_response(self) -> Response {
        (self.0, Json(self.1)).into_response()
    }
}

/// The caller, once the feature is known to be on.
fn caller(
    state: &AppState,
    who: Result<Authed, ApiError>,
) -> Result<bragnan_identity::session::AuthContext, Refused> {
    let Authed(ctx) = who.map_err(|e| Refused::from(e.0))?;
    if !state.cfg.features.has("openai_api") {
        return Err(Refused::new(
            StatusCode::NOT_FOUND,
            "invalid_request_error",
            Some("feature_off"),
            "This is off on this Bragnan. An administrator turns it on in Administration, Features.",
        ));
    }
    Ok(ctx)
}

#[utoipa::path(get, operation_id = "openaiModels", path = "/api/v1/openai/models", tag = "openai",
    responses((status = 200, description = "The list of models, as OpenAI writes it: `bragnan`"),
              (status = 404, description = "An administrator has not turned it on")))]
pub async fn models(
    State(state): State<AppState>,
    who: Result<Authed, ApiError>,
) -> Result<Json<Value>, Refused> {
    caller(&state, who)?;
    Ok(Json(json!({
        "object": "list",
        "data": [{ "id": MODEL, "object": "model", "created": 0, "owned_by": MODEL }],
    })))
}

#[derive(Debug, Deserialize)]
struct Asked {
    model: String,
    messages: Vec<Said>,
    #[serde(default)]
    stream: bool,
    #[serde(default)]
    stream_options: Option<StreamOptions>,
    /// Functions of the program: the assistant has its own tools, and never runs those.
    #[serde(default)]
    tools: Vec<Value>,
}

#[derive(Debug, Deserialize)]
struct StreamOptions {
    #[serde(default)]
    include_usage: bool,
}

#[derive(Debug, Deserialize)]
struct Said {
    role: String,
    #[serde(default)]
    content: Value,
}

/// The text of a message, written whole or in parts. `None`: it holds something else than text.
fn text_of(content: &Value) -> Option<String> {
    match content {
        Value::Null => Some(String::new()),
        Value::String(s) => Some(s.clone()),
        Value::Array(parts) => parts
            .iter()
            .map(|p| (p["type"] == "text").then(|| p["text"].as_str()).flatten())
            .collect::<Option<Vec<_>>>()
            .map(|t| t.join("\n")),
        _ => None,
    }
}

/// What a program sent, as Bragnan needs it.
#[derive(Debug, PartialEq, Eq)]
struct Conversation {
    /// The last message of the person: the request.
    last: String,
    /// What it had said to the model, and what was said before, for a conversation Bragnan does not know.
    before: String,
    /// What the person had written before this message, then with it.
    known_as: Option<Vec<u8>>,
    becomes: Vec<u8>,
}

fn digest<'a>(said: impl Iterator<Item = &'a str>) -> Vec<u8> {
    let mut all = Sha256::new();
    for text in said {
        all.update((text.len() as u64).to_be_bytes());
        all.update(text.as_bytes());
    }
    all.finalize().to_vec()
}

fn conversation(messages: &[Said]) -> Result<Conversation, Refused> {
    let mut said: Vec<(&str, String)> = Vec::with_capacity(messages.len());
    for m in messages {
        let text = text_of(&m.content)
            .ok_or_else(|| Refused::bad("Only text can be sent here. Send files to Bragnan in its app."))?;
        said.push((m.role.as_str(), text));
    }
    let Some(("user", last)) = said.pop() else {
        return Err(Refused::bad(
            "The last message must be the one of the person (role `user`).",
        ));
    };
    if last.trim().is_empty() {
        return Err(Refused::bad("The last message is empty."));
    }
    let mine: Vec<&str> = said
        .iter()
        .filter(|(r, _)| *r == "user")
        .map(|(_, t)| t.as_str())
        .collect();
    let known_as = (!mine.is_empty()).then(|| digest(mine.iter().copied()));
    let becomes = digest(mine.iter().copied().chain([last.as_str()]));
    let mut before = String::new();
    for (role, text) in said.iter().filter(|(_, t)| !t.trim().is_empty()) {
        let who = match *role {
            "user" => "The person",
            "assistant" => "The answer they had",
            // `system` and `developer`: what the program is for.
            _ => "The program",
        };
        before.push_str(&format!("{who}:\n{}\n\n", text.trim()));
    }
    Ok(Conversation {
        last,
        before,
        known_as,
        becomes,
    })
}

/// The first message of a conversation Bragnan does not know: what came before is told apart from the request, and
/// its beginning is left out when it is longer than what a request holds.
fn first(c: &Conversation) -> String {
    const APART: &str = "\n\n---\nWhat the program I write from sent with it:\n\n";
    const CUT: &str = "[The beginning is left out.]\n";
    let before = c.before.trim_end();
    let taken = c.last.chars().count() + APART.chars().count() + CUT.chars().count();
    let room = runs::MAX_INPUT_CHARS.saturating_sub(taken);
    if before.is_empty() || room == 0 {
        return c.last.clone();
    }
    let over = before.chars().count().saturating_sub(room);
    if over == 0 {
        return format!("{}{APART}{before}", c.last);
    }
    let kept: String = before.chars().skip(over).collect();
    format!("{}{APART}{CUT}{kept}", c.last)
}

async fn start(state: &AppState, scope: Scope, c: &Conversation) -> Result<Run, Error> {
    let known: Option<Uuid> = match &c.known_as {
        None => None,
        Some(history) => {
            let mut tx = state.db.scoped(scope).await?;
            let found = sqlx::query_scalar(
                "SELECT id FROM conversations
                  WHERE user_id = app_user() AND program_history = $1 AND archived_at IS NULL
                  ORDER BY updated_at DESC LIMIT 1",
            )
            .bind(history)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?;
            tx.commit().await.map_err(db_err)?;
            found
        }
    };
    let (run, _) = runs::start(
        &state.db,
        scope,
        StartRun {
            text: if known.is_some() { c.last.clone() } else { first(c) },
            conversation_id: known,
            ..StartRun::default()
        },
    )
    .await?;
    let mut tx = state.db.scoped(scope).await?;
    sqlx::query("UPDATE conversations SET program_history = $2 WHERE id = $1 AND user_id = app_user()")
        .bind(run.conversation_id)
        .bind(&c.becomes)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(run)
}

/// What of an answer can leave while it is written: whole lines, up to the first block. A chart, a table one can
/// sort or a form is a block that only Bragnan draws: it is written out once the answer is whole.
#[derive(Debug, Default)]
struct Written {
    text: String,
    /// What left, in bytes of `text`.
    sent: usize,
    /// Something already left: what does not follow it starts a paragraph.
    any: bool,
    /// A piece was missed: nothing more leaves before the end.
    lost: bool,
}

impl Written {
    /// A piece of the answer, at `at` characters from its start; returns what can leave.
    fn add(&mut self, at: usize, piece: &str) -> String {
        if at == 0 && !self.text.is_empty() {
            // The assistant writes again after using a tool.
            *self = Self {
                any: self.any,
                ..Self::default()
            };
        }
        if at != self.text.chars().count() {
            self.lost = true;
        }
        if self.lost {
            return String::new();
        }
        self.text.push_str(piece);
        let mut upto = self.sent;
        for line in self.text[self.sent..].split_inclusive('\n') {
            if !line.ends_with('\n') || line.trim_start().starts_with("```") {
                break;
            }
            upto += line.len();
        }
        let ready = self.text[self.sent..upto].to_owned();
        let opening = self.sent == 0;
        self.sent = upto;
        self.leaves(opening, ready)
    }

    fn leaves(&mut self, opening: bool, ready: String) -> String {
        if ready.is_empty() {
            return ready;
        }
        let apart = opening && self.any;
        self.any = true;
        if apart { format!("\n\n{ready}") } else { ready }
    }

    /// The answer is whole: what of it did not leave yet.
    fn rest<'a>(&self, answer: &'a str) -> (&'a str, bool) {
        match answer.strip_prefix(&self.text[..self.sent]) {
            Some(rest) => (rest, self.sent == 0 && self.any),
            None => (answer, self.any),
        }
    }
}

/// What the person's language and the address of the instance make of a text of the assistant.
struct Reader {
    locale: String,
    base: String,
}

impl Reader {
    fn links(&self, text: &str) -> String {
        bragnan_core::app_links::absolute(text, &self.base)
    }

    fn whole(&self, text: &str) -> String {
        bragnan_views::copy(&self.links(text), &texts(&self.locale).views, &self.locale).markdown
    }
}

/// What happens to the request, for whoever waits for its answer.
enum Told {
    Piece(String),
    End(Box<Run>),
    Failed(String),
}

fn follow(
    state: AppState,
    scope: Scope,
    run_id: Uuid,
    reader: Reader,
) -> impl futures_util::Stream<Item = Told> {
    async_stream::stream! {
        // Subscribed before the first reading, so that nothing said in between is missed.
        let mut rx = state.hub.subscribe();
        let mut written = Written::default();
        let mut cursor = 0;
        let mut read_again = false;
        let until = tokio::time::Instant::now() + LONGEST;
        loop {
            let read = async {
                let mut tx = state.db.scoped(scope).await?;
                let batch = events::list_after(&mut tx, run_id, cursor, BATCH as i64).await?;
                let run = runs::get(&mut tx, run_id).await?;
                Ok::<_, Error>((batch, run))
            };
            let (batch, run) = match read.await {
                Ok(r) => r,
                Err(e) => {
                    tracing::warn!(error = %e.message, %run_id, "run not read; its answer ends here");
                    yield Told::Failed("Bragnan could not read its answer.".into());
                    return;
                }
            };
            let new = !batch.is_empty();
            let more = batch.len() == BATCH;
            for e in batch {
                cursor = e.seq;
                if e.kind != "message.created" || e.payload["role"] != "agent" {
                    continue;
                }
                let answer = e.payload["content"].as_str().unwrap_or_default();
                let (rest, apart) = written.rest(answer);
                let rest = reader.whole(rest);
                if !rest.trim().is_empty() {
                    yield Told::Piece(if apart { format!("\n\n{rest}") } else { rest });
                }
                written = Written { any: true, ..Written::default() };
            }
            // The rest is there already: nobody will say that it comes.
            if more {
                continue;
            }
            if run.status().is_terminal() {
                // Read before its last events: they are read again, but not for ever when they are gone.
                if run.last_seq > cursor && (new || !read_again) {
                    read_again = true;
                    continue;
                }
                match (run.status.as_str(), &run.error_message) {
                    ("succeeded", _) => yield Told::End(Box::new(run)),
                    (_, Some(why)) => yield Told::Failed(why.clone()),
                    _ => yield Told::Failed("The request was stopped.".into()),
                }
                return;
            }
            if tokio::time::Instant::now() >= until {
                yield Told::Failed("Bragnan is still working on it: its answer will be in its app.".into());
                return;
            }
            let deadline = tokio::time::Instant::now() + POLL;
            loop {
                match tokio::time::timeout_at(deadline, rx.recv()).await {
                    Ok(Ok(HubMessage::Delta { run_id: of, data })) if of == run_id => {
                        let at = data["at"].as_u64().unwrap_or_default();
                        let piece = data["text"].as_str().unwrap_or_default();
                        let ready = written.add(usize::try_from(at).unwrap_or(usize::MAX), piece);
                        if !ready.is_empty() {
                            yield Told::Piece(reader.links(&ready));
                        }
                    }
                    Ok(Ok(HubMessage::Event { run_id: of, seq })) if of == run_id && seq > cursor => break,
                    Ok(Ok(HubMessage::Resync)) | Ok(Err(RecvError::Lagged(_))) => {
                        written.lost = true;
                        break;
                    }
                    Ok(Ok(_)) => {}
                    Ok(Err(RecvError::Closed)) => {
                        yield Told::Failed("Bragnan is restarting: its answer will be in its app.".into());
                        return;
                    }
                    Err(_) => break,
                }
            }
        }
    }
}

fn usage(run: &Run) -> Value {
    json!({
        "prompt_tokens": run.tokens_in,
        "completion_tokens": run.tokens_out,
        "total_tokens": run.tokens_in + run.tokens_out,
    })
}

/// The answer of the assistant to the last message, whole or as it is written (`stream`), as OpenAI writes it. The
/// only model is `bragnan`. Functions and pictures are refused; the other options of a model change nothing.
#[utoipa::path(post, operation_id = "openaiChatCompletions", path = "/api/v1/openai/chat/completions", tag = "openai",
    request_body(content = Object, description = "`model`, `messages` and `stream`, as OpenAI writes them"),
    responses((status = 200, description = "The answer, or its pieces as server-sent events"),
              (status = 400, description = "Something of the request is not possible here"),
              (status = 404, description = "An administrator has not turned it on, or another model was asked for")))]
pub async fn chat(
    State(state): State<AppState>,
    who: Result<Authed, ApiError>,
    body: Bytes,
) -> Result<Response, Refused> {
    let ctx = caller(&state, who)?;
    let asked: Asked = serde_json::from_slice(&body)
        .map_err(|e| Refused::bad(&format!("This is not a request for a chat completion: {e}.")))?;
    if asked.model != MODEL {
        return Err(Refused::new(
            StatusCode::NOT_FOUND,
            "invalid_request_error",
            Some("model_not_found"),
            "The only model here is `bragnan`. Which model really answers is chosen in Bragnan.",
        ));
    }
    if !asked.tools.is_empty() {
        return Err(Refused::bad(
            "Bragnan has its own tools and does not run the functions of a program: send the request without `tools`.",
        ));
    }
    let c = conversation(&asked.messages)?;
    let scope = ctx.scope();
    let run = start(&state, scope, &c).await?;
    let locale: String = {
        let mut tx = state.db.scoped(scope).await?;
        sqlx::query_scalar("SELECT locale FROM users WHERE id = app_user()")
            .fetch_one(&mut *tx)
            .await
            .map_err(db_err)?
    };
    let reader = Reader {
        locale,
        base: state.cfg.public_url.clone(),
    };
    let id = format!("chatcmpl-{}", run.id.simple());
    let created = run.created_at.unix_timestamp();
    let told = follow(state, scope, run.id, reader);
    if asked.stream {
        let with_usage = asked.stream_options.is_some_and(|o| o.include_usage);
        return Ok(streamed(told, id, created, with_usage));
    }
    let mut told = std::pin::pin!(told);
    let mut answer = String::new();
    while let Some(t) = futures_util::StreamExt::next(&mut told).await {
        match t {
            Told::Piece(p) => answer.push_str(&p),
            Told::Failed(why) => {
                return Err(Refused::new(
                    StatusCode::BAD_GATEWAY,
                    "server_error",
                    Some("request_failed"),
                    &why,
                ));
            }
            Told::End(run) => {
                return Ok(Json(json!({
                    "id": id, "object": "chat.completion", "created": created, "model": MODEL,
                    "choices": [{ "index": 0, "finish_reason": "stop", "logprobs": null,
                                  "message": { "role": "assistant", "content": answer.trim(), "refusal": null } }],
                    "usage": usage(&run),
                }))
                .into_response());
            }
        }
    }
    // `follow` ends with one of the two above.
    Err(Refused::new(
        StatusCode::BAD_GATEWAY,
        "server_error",
        Some("request_failed"),
        "The request ended without an answer.",
    ))
}

fn streamed(
    told: impl futures_util::Stream<Item = Told> + Send + 'static,
    id: String,
    created: i64,
    with_usage: bool,
) -> Response {
    let chunk = move |choices: Value, usage: Option<Value>| {
        let mut c = json!({ "id": id, "object": "chat.completion.chunk", "created": created, "model": MODEL,
                            "choices": choices });
        if let Some(u) = usage {
            c["usage"] = u;
        }
        Event::default().data(c.to_string())
    };
    let piece =
        |delta: Value, finish: Option<&str>| json!([{ "index": 0, "delta": delta, "finish_reason": finish }]);
    let stream = async_stream::stream! {
        yield Ok::<Event, Infallible>(chunk(piece(json!({ "role": "assistant", "content": "" }), None), None));
        for await t in told {
            match t {
                Told::Piece(text) => yield Ok(chunk(piece(json!({ "content": text }), None), None)),
                Told::Failed(why) => {
                    let said = json!({ "error": { "message": why, "type": "server_error", "param": null,
                                                  "code": "request_failed" } });
                    yield Ok(Event::default().data(said.to_string()));
                    return;
                }
                Told::End(run) => {
                    yield Ok(chunk(piece(json!({}), Some("stop")), None));
                    if with_usage {
                        yield Ok(chunk(json!([]), Some(usage(&run))));
                    }
                }
            }
        }
        yield Ok(Event::default().data("[DONE]"));
    };
    // Nothing on the way may keep the pieces to send them together (see `runs::stream`).
    (
        [
            (header::CACHE_CONTROL, "no-store, no-transform"),
            (HeaderName::from_static("x-accel-buffering"), "no"),
        ],
        Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(15))),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn said(role: &str, content: Value) -> Said {
        Said {
            role: role.into(),
            content,
        }
    }

    #[test]
    fn a_conversation_is_found_by_what_the_person_wrote() {
        let one = conversation(&[said("system", json!("Be brief.")), said("user", json!("Hello"))])
            .ok()
            .unwrap();
        assert_eq!(one.known_as, None);
        assert!(first(&one).starts_with("Hello") && first(&one).contains("Be brief."));
        // Longer than what a request holds: its end is what counts.
        let long = Conversation {
            before: format!("start {} end", "é".repeat(runs::MAX_INPUT_CHARS)),
            ..conversation(&[said("user", json!("Hello"))]).ok().unwrap()
        };
        let sent = first(&long);
        assert_eq!(sent.chars().count(), runs::MAX_INPUT_CHARS);
        assert!(sent.ends_with(" end") && !sent.contains("start "));
        // The same words in parts, and an answer the program changed on its way: still the same conversation.
        let two = conversation(&[
            said("system", json!("Be brief.")),
            said("user", json!([{ "type": "text", "text": "Hello" }])),
            said("assistant", json!("Hi!")),
            said("user", json!("And then?")),
        ])
        .ok()
        .unwrap();
        assert_eq!(two.known_as, Some(one.becomes));
        assert_eq!(two.last, "And then?");
        // Where a message ends counts.
        assert_ne!(digest(["ab", "c"].into_iter()), digest(["a", "bc"].into_iter()));
    }

    #[test]
    fn what_is_not_a_message_of_the_person_is_refused() {
        assert!(conversation(&[]).is_err());
        assert!(conversation(&[said("assistant", json!("Hi"))]).is_err());
        assert!(conversation(&[said("user", json!("  "))]).is_err());
        let picture = json!([{ "type": "image_url", "image_url": { "url": "data:," } }]);
        assert!(conversation(&[said("user", picture)]).is_err());
    }

    #[test]
    fn lines_leave_as_they_are_written_and_a_block_waits_for_the_end() {
        let mut w = Written::default();
        assert_eq!(w.add(0, "One"), "");
        assert_eq!(w.add(3, " line\nTwo"), "One line\n");
        assert_eq!(w.add(12, "\n```chart\n{}\n"), "Two\n");
        assert_eq!(w.add(25, "```\nAfter\n"), "");
        let whole = "One line\nTwo\n```chart\n{}\n```\nAfter\n";
        assert_eq!(w.rest(whole), ("```chart\n{}\n```\nAfter\n", false));
    }

    #[test]
    fn what_is_written_after_a_tool_is_a_paragraph_of_its_own() {
        let mut w = Written::default();
        assert_eq!(w.add(0, "I look.\n"), "I look.\n");
        assert_eq!(w.add(0, "Found.\n"), "\n\nFound.\n");
        assert_eq!(w.rest("Found.\nHere it is."), ("Here it is.", false));
        // Nothing of it was sent, or something else was: all of it, apart.
        assert_eq!(w.rest("Something else"), ("Something else", true));
    }

    #[test]
    fn a_missed_piece_loses_nothing() {
        let mut w = Written::default();
        assert_eq!(w.add(0, "One\n"), "One\n");
        assert_eq!(w.add(9, "Three\n"), "");
        assert_eq!(w.add(15, "Four\n"), "");
        assert_eq!(
            w.rest("One\nTwo\n\nThree\nFour\n"),
            ("Two\n\nThree\nFour\n", false)
        );
    }
}

//! What is asked of an API before a connection is saved: whether the key works, and what the API
//! can do.

use std::time::Duration;

use bragnan_net::reqwest::Method;
use bragnan_net::reqwest::header::{ACCEPT, CONTENT_TYPE, HeaderMap, HeaderValue};
use bragnan_net::way_out::Out;
use serde_json::json;
use uuid::Uuid;

use crate::http::{Answer, Call, Failure, Key, Net, address, send};
use crate::services::Check;
use crate::{Kind, MAX_DOCUMENT, Operation, Target, endpoint, graphql, http, oauth2, openapi};

/// One call of the assistant or of a check.
#[derive(Debug, Clone, Default)]
pub struct Request<'a> {
    pub method: Option<Method>,
    pub path: &'a str,
    pub query: Option<&'a serde_json::Value>,
    pub headers: Vec<(&'a str, &'a str)>,
    /// Sent as JSON, or as it is when it is a text.
    pub body: Option<&'a serde_json::Value>,
    pub max: usize,
}

/// Sends a request to the API of `target`, signed with `key`. `secret_id`: the key's item, when it
/// is saved.
pub async fn request(
    target: &Target,
    key: Option<Key>,
    secret_id: Option<Uuid>,
    request: Request<'_>,
    net: Net<'_>,
) -> Result<Answer, Failure> {
    let url = address(&target.base_url, request.path, request.query, &target.auth)?;
    let (_, policy) = endpoint(&target.base_url, net.private).map_err(|_| Failure::NotAllowed)?;
    let mut headers = HeaderMap::new();
    headers.insert(ACCEPT, HeaderValue::from_static("application/json, */*;q=0.5"));
    let mut body = Vec::new();
    if let Some(sent) = request.body {
        let kind = match sent {
            serde_json::Value::String(text) => {
                body = text.clone().into_bytes();
                "text/plain; charset=utf-8"
            }
            json => {
                body = serde_json::to_vec(json)
                    .map_err(|_| Failure::Invalid("the body cannot be written".into()))?;
                "application/json"
            }
        };
        headers.insert(CONTENT_TYPE, HeaderValue::from_static(kind));
    }
    let fixed = target.headers.iter().map(|(k, v)| (k.as_str(), v.as_str()));
    // The connection's own headers win over those of the call.
    for (name, value) in request.headers.into_iter().chain(fixed) {
        let value = HeaderValue::from_str(value)
            .map_err(|_| Failure::Invalid(format!("invalid value for header {name}")))?;
        headers.insert(http::header_name(name)?, value);
    }
    let method = request.method.unwrap_or(if body.is_empty() {
        Method::GET
    } else {
        Method::POST
    });
    let call = Call {
        method,
        url,
        policy,
        headers,
        body,
        max: request.max,
        timeout: Duration::from_secs(45),
    };
    match key {
        Some(key) => {
            let (auth, mut key) = oauth2::exchange(&target.auth, key, secret_id, net).await?;
            let answer = send(call, &auth, Some(&mut key), net.out).await?;
            if answer.status == 401
                && let Some(id) = secret_id
            {
                oauth2::forget(id);
            }
            Ok(answer)
        }
        None if target.auth == crate::Auth::None && target.secret_headers.is_empty() => {
            send(call, &target.auth, None, net.out).await
        }
        None => Err(Failure::Key("no_key")),
    }
}

/// What a check found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Checked {
    /// The API answers and takes the key.
    Works,
    /// The API answers, and nothing in its answer tells whether the key is right: its address was read,
    /// for want of a better one to try.
    Answers,
    /// The code of what is wrong.
    Failed(&'static str),
}

impl Checked {
    /// As the connection keeps it.
    pub fn status(self) -> &'static str {
        match self {
            Checked::Works => "ok",
            Checked::Answers => "answers",
            Checked::Failed(code) => code,
        }
    }
}

/// Whether the API answers and the key works. A request is always made. `refused_at`: a path where this API
/// refused a key before, read when nothing better is known: what asked "who are you?" once tells a right key
/// from a wrong one.
pub async fn check(
    target: &Target,
    refused_at: Option<&str>,
    key: Option<Key>,
    secret_id: Option<Uuid>,
    net: Net<'_>,
) -> Checked {
    let refused_at = refused_at.filter(|_| target.check.is_none() && target.kind == Kind::Rest);
    let graphql_query;
    let asked = match (&target.check, target.kind) {
        (Some(Check::Rest { method, path, body }), _) => Request {
            method: Method::from_bytes(method.as_bytes()).ok(),
            path,
            body: body.as_ref(),
            max: 64 * 1024,
            ..Request::default()
        },
        (Some(Check::Graphql { query }), _) => {
            graphql_query = json!({ "query": query });
            Request {
                body: Some(&graphql_query),
                max: 64 * 1024,
                ..Request::default()
            }
        }
        (None, Kind::Graphql) => {
            graphql_query = json!({ "query": "{ __typename }" });
            Request {
                body: Some(&graphql_query),
                max: 64 * 1024,
                ..Request::default()
            }
        }
        (None, Kind::Rest) => Request {
            path: refused_at.unwrap_or_default(),
            max: 64 * 1024,
            ..Request::default()
        },
    };
    let answer = match request(target, key, secret_id, asked, net).await {
        Ok(answer) => answer,
        Err(f) => return Checked::Failed(f.code()),
    };
    if answer.refused.is_some() {
        return Checked::Failed(ADDRESS_REFUSED);
    }
    if refused_at.is_some() {
        return where_it_refused(&answer);
    }
    if target.check.is_none() && target.kind == Kind::Rest {
        return at_its_address(target, &answer);
    }
    match state_of(target.kind, &answer) {
        Ok(()) => Checked::Works,
        Err(code) => Checked::Failed(code),
    }
}

/// The code of an answer that comes from what protects the site, not from the API: the address of this server
/// is refused, whatever the key is.
const ADDRESS_REFUSED: &str = "address_refused";

/// What the answer at the address of an API says: often "nothing here", which is an answer all the same.
/// Only "who are you?" says something of the key.
fn at_its_address(target: &Target, answer: &Answer) -> Checked {
    match answer.status {
        401 => Checked::Failed("unauthorized"),
        s if (200..300).contains(&s) && target.auth == crate::Auth::None => Checked::Works,
        _ => Checked::Answers,
    }
}

/// What the answer says at a path that asked who is calling: anything but the same question knows the key, even
/// when what was there is gone, or closed to this key.
fn where_it_refused(answer: &Answer) -> Checked {
    match answer.status {
        400 | 403..=428 => Checked::Works,
        _ => match state_of(Kind::Rest, answer) {
            Ok(()) => Checked::Works,
            Err(code) => Checked::Failed(code),
        },
    }
}

/// What a service that speaks JSON-RPC says when it refuses, which it does with a status of 200.
pub fn rpc_error(answer: &serde_json::Value) -> Option<&str> {
    answer.get("jsonrpc")?;
    let error = answer.get("error").filter(|e| !e.is_null())?;
    Some(error["message"].as_str().unwrap_or_default())
}

/// What an answer says of the connection.
fn state_of(kind: Kind, answer: &Answer) -> Result<(), &'static str> {
    match answer.status {
        401 | 403 => Err("unauthorized"),
        429 => Err("rate_limited"),
        404 | 405 => Err("not_found"),
        s if s >= 500 => Err("unreachable"),
        s if (200..300).contains(&s) => {
            if kind == Kind::Rest {
                // Slack answers 200 to a refused key, and says so in the body; so does what speaks JSON-RPC.
                let refused = serde_json::from_str::<serde_json::Value>(&answer.body)
                    .is_ok_and(|b| b["ok"] == false || rpc_error(&b).is_some());
                return if refused { Err("unauthorized") } else { Ok(()) };
            }
            // GraphQL answers 200 to a refused key, with errors and no data.
            let body: serde_json::Value = serde_json::from_str(&answer.body).map_err(|_| "not_graphql")?;
            if body.get("data").is_some_and(|d| !d.is_null()) {
                Ok(())
            } else if body.get("errors").is_some() {
                Err("unauthorized")
            } else {
                Err("not_graphql")
            }
        }
        _ => Err("refused"),
    }
}

/// What an API can do, with where it came from.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Found {
    pub operations: Vec<Operation>,
    pub title: Option<String>,
    /// The address its document gives.
    pub server: Option<String>,
    pub cut: bool,
}

/// Reads what the API can do: its document, its GraphQL schema, or the operations Bragnan lists.
/// `document`: a document the person gave instead of an address.
pub async fn discover(
    target: &Target,
    document: Option<&str>,
    key: Option<Key>,
    secret_id: Option<Uuid>,
    net: Net<'_>,
) -> Result<Found, &'static str> {
    if target.kind == Kind::Graphql {
        let body = json!({ "query": graphql::INTROSPECTION });
        let asked = Request {
            body: Some(&body),
            max: MAX_DOCUMENT,
            ..Request::default()
        };
        let answer = request(target, key, secret_id, asked, net)
            .await
            .map_err(|f| f.code())?;
        state_of(Kind::Graphql, &answer)?;
        if answer.truncated {
            return Err("too_large");
        }
        return in_background(move || {
            let schema = serde_json::from_str(&answer.body).map_err(|_| "no_schema")?;
            let (operations, cut) = graphql::operations(&schema)?;
            Ok(Found {
                operations,
                cut,
                ..Found::default()
            })
        })
        .await;
    }
    let (text, from) = match (document, &target.openapi_url) {
        (Some(text), _) => (text.to_owned(), None),
        (None, Some(url)) => (read_document(target, url, key, net).await?, Some(url.clone())),
        (None, None) => {
            let operations = target.operations.iter().filter_map(|o| o.operation().ok());
            return Ok(Found {
                operations: operations.collect(),
                ..Found::default()
            });
        }
    };
    let base = target.base_url.clone();
    in_background(move || {
        let doc = openapi::parse(&text, Some(&base), from.as_deref())?;
        Ok(Found {
            operations: doc.operations,
            title: doc.title,
            server: doc.server,
            cut: doc.cut,
        })
    })
    .await
}

/// Downloads a document whose API has no address yet: without any key.
pub async fn document(url: &str, net: Net<'_>) -> Result<String, &'static str> {
    let (_, policy) = endpoint(url, net.private)?;
    fetch(url, policy, net.out).await
}

/// Reads a document and gives it back.
pub async fn parse(text: String, from: Option<String>) -> Result<(openapi::Document, String), &'static str> {
    in_background(move || {
        let doc = openapi::parse(&text, None, from.as_deref())?;
        Ok((doc, text))
    })
    .await
}

/// A large document takes a moment to read: never on the threads that answer requests.
async fn in_background<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, &'static str> + Send + 'static,
) -> Result<T, &'static str> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| "not_openapi")?
}

/// Downloads an OpenAPI document. A self-hosted API often asks for the key to show its own: the
/// key is sent only when the document is on the connection's own address.
async fn read_document(
    target: &Target,
    url: &str,
    key: Option<Key>,
    net: Net<'_>,
) -> Result<String, &'static str> {
    let (document, policy) = endpoint(url, net.private)?;
    let base = bragnan_net::Url::parse(&target.base_url).map_err(|_| "invalid")?;
    if document.origin() == base.origin() {
        let mut headers = HeaderMap::new();
        headers.insert(ACCEPT, HeaderValue::from_static("application/json, */*;q=0.5"));
        let call = Call {
            method: Method::GET,
            url: document,
            policy,
            headers,
            body: Vec::new(),
            max: MAX_DOCUMENT,
            timeout: Duration::from_secs(60),
        };
        let answer = match key {
            Some(key) => {
                let (auth, mut key) = oauth2::exchange(&target.auth, key, None, net)
                    .await
                    .map_err(|f| f.code())?;
                send(call, &auth, Some(&mut key), net.out).await
            }
            None => send(call, &crate::Auth::None, None, net.out).await,
        }
        .map_err(|f| f.code())?;
        if answer.truncated {
            return Err("too_large");
        }
        if answer.ok() {
            return Ok(answer.body);
        }
        if !(300..400).contains(&answer.status) {
            return Err(state_of(Kind::Rest, &answer).err().unwrap_or("refused"));
        }
    }
    fetch(url, policy, net.out).await
}

/// A public download, redirects included; nothing secret is sent.
async fn fetch(url: &str, policy: bragnan_net::Policy, out: Option<&Out>) -> Result<String, &'static str> {
    let bytes = bragnan_net::download_by(url, policy, Duration::from_secs(60), MAX_DOCUMENT, out)
        .await
        .map_err(|e| match e {
            bragnan_net::DownloadError::TooLarge => "too_large",
            bragnan_net::DownloadError::Status(_) => "not_found",
            bragnan_net::DownloadError::Net(
                bragnan_net::NetError::Forbidden | bragnan_net::NetError::HttpsRequired,
            ) => "not_allowed",
            _ => "unreachable",
        })?;
    String::from_utf8(bytes).map_err(|_| "not_openapi")
}

//! Stand-in address books for tests (feature `testing`), on one loopback port: the People API under `/v1`, Microsoft
//! Graph under `/v1.0`, and a CardDAV server under `/card` (well-known redirect, principal, home, one address book).
//! Google and Graph accept the bearer tokens `accepts` approves; CardDAV accepts [`USER`] / [`PASSWORD`]. Never use it
//! outside tests.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use base64::Engine as _;
use serde_json::{Value, json};

pub const USER: &str = "ada";
pub const PASSWORD: &str = "app-password-1";
const BOOK: &str = "/card/books/ada/people/";

type Accepts = Arc<dyn Fn(&str) -> bool + Send + Sync>;

#[derive(Default)]
struct Shared {
    google: Vec<Value>,
    graph: Vec<Value>,
    /// Name of the card → (its text, how many times it changed).
    cards: BTreeMap<String, (String, u32)>,
    down: bool,
    log: Vec<String>,
}

#[derive(Clone)]
pub struct Standin {
    /// `http://127.0.0.1:<port>`.
    pub url: String,
    shared: Arc<Mutex<Shared>>,
}

impl Standin {
    /// As the People API gives them, two on each page.
    pub fn set_google(&self, people: Vec<Value>) {
        self.shared.lock().unwrap().google = people;
    }

    /// As Graph gives them, two on each page.
    pub fn set_graph(&self, contacts: Vec<Value>) {
        self.shared.lock().unwrap().graph = contacts;
    }

    pub fn put_card(&self, name: &str, vcard: &str) {
        let mut s = self.shared.lock().unwrap();
        let n = s.cards.get(name).map_or(1, |c| c.1 + 1);
        s.cards.insert(name.to_owned(), (vcard.to_owned(), n));
    }

    pub fn remove_card(&self, name: &str) {
        self.shared.lock().unwrap().cards.remove(name);
    }

    /// Every request is answered with an error of the server.
    pub fn set_down(&self, down: bool) {
        self.shared.lock().unwrap().down = down;
    }

    /// Requests seen (`METHOD path`), then forgotten.
    pub fn take_log(&self) -> Vec<String> {
        std::mem::take(&mut self.shared.lock().unwrap().log)
    }
}

pub async fn start(accepts: Accepts) -> Standin {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let standin = Standin {
        url: format!("http://{}", listener.local_addr().unwrap()),
        shared: Arc::default(),
    };
    let app = Router::new()
        .fallback(handle)
        .with_state((standin.clone(), accepts));
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    standin
}

fn answer(v: &Value) -> Response {
    ([(header::CONTENT_TYPE, "application/json")], v.to_string()).into_response()
}

fn dav(inner: &str) -> Response {
    (
        StatusCode::MULTI_STATUS,
        [(header::CONTENT_TYPE, "application/xml; charset=utf-8")],
        format!(
            r#"<?xml version="1.0"?><d:multistatus xmlns:d="DAV:" xmlns:k="urn:ietf:params:xml:ns:carddav">{inner}</d:multistatus>"#
        ),
    )
        .into_response()
}

fn found(href: &str, props: &str) -> String {
    format!(
        "<d:response><d:href>{href}</d:href><d:propstat><d:prop>{props}</d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>"
    )
}

/// Two of `all` from where the query says, and where the following ones start.
fn page<'a>(all: &'a [Value], uri: &Uri, name: &str) -> (&'a [Value], Option<usize>) {
    let from: usize = url::form_urlencoded::parse(uri.query().unwrap_or_default().as_bytes())
        .find(|(k, _)| k == name)
        .and_then(|(_, v)| v.parse().ok())
        .unwrap_or(0);
    let end = (from + 2).min(all.len());
    (&all[from.min(end)..end], (end < all.len()).then_some(end))
}

async fn handle(
    State((st, accepts)): State<(Standin, Accepts)>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let path = uri.path().to_owned();
    let mut s = st.shared.lock().unwrap();
    s.log.push(format!("{method} {path}"));
    if s.down {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let sent = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if path.starts_with("/v1") {
        if !sent.strip_prefix("Bearer ").is_some_and(|t| accepts(t)) {
            return StatusCode::UNAUTHORIZED.into_response();
        }
        return match path.as_str() {
            "/v1/people/me/connections" => {
                let (some, rest) = page(&s.google, &uri, "pageToken");
                let mut v = json!({ "connections": some });
                if let Some(n) = rest {
                    v["nextPageToken"] = json!(n.to_string());
                }
                answer(&v)
            }
            "/v1.0/me/contacts" => {
                let (some, rest) = page(&s.graph, &uri, "$skip");
                let mut v = json!({ "value": some });
                if let Some(n) = rest {
                    v["@odata.nextLink"] = json!(format!("{}/v1.0/me/contacts?$skip={n}", st.url));
                }
                answer(&v)
            }
            _ => StatusCode::NOT_FOUND.into_response(),
        };
    }
    if path == "/.well-known/carddav" {
        return (StatusCode::MOVED_PERMANENTLY, [(header::LOCATION, "/card/")]).into_response();
    }
    if !path.starts_with("/card/") {
        return StatusCode::NOT_FOUND.into_response();
    }
    let basic = base64::engine::general_purpose::STANDARD.encode(format!("{USER}:{PASSWORD}"));
    if sent != format!("Basic {basic}") {
        return (
            StatusCode::UNAUTHORIZED,
            [(header::WWW_AUTHENTICATE, "Basic realm=\"card\"")],
        )
            .into_response();
    }
    let deep = headers.get("depth").is_some_and(|d| d == "1");
    let collection = "<d:resourcetype><d:collection/></d:resourcetype>";
    let book = "<d:resourcetype><d:collection/><k:addressbook/></d:resourcetype>";
    match (method.as_str(), path.as_str()) {
        ("PROPFIND", "/card/") => dav(&found(
            "/card/",
            &format!(
                "{collection}<d:current-user-principal><d:href>/card/ada/</d:href></d:current-user-principal>"
            ),
        )),
        ("PROPFIND", "/card/ada/") => dav(&found(
            "/card/ada/",
            "<k:addressbook-home-set><d:href>/card/books/ada/</d:href></k:addressbook-home-set>",
        )),
        ("PROPFIND", "/card/books/ada/") => {
            dav(&(found("/card/books/ada/", collection) + &found(BOOK, book)))
        }
        ("PROPFIND", BOOK) => {
            let mut inner = found(BOOK, book);
            if deep {
                for (name, (_, n)) in &s.cards {
                    let etag = format!("<d:getetag>\"{n}\"</d:getetag><d:resourcetype/>");
                    inner += &found(&format!("{BOOK}{name}"), &etag);
                }
            }
            dav(&inner)
        }
        ("REPORT", BOOK) => {
            let asked = String::from_utf8_lossy(&body);
            let mut inner = String::new();
            for (name, (text, n)) in &s.cards {
                let href = format!("{BOOK}{name}");
                if asked.contains(&href) {
                    let text = crate::caldav::xml_escape(text);
                    let props =
                        format!("<d:getetag>\"{n}\"</d:getetag><k:address-data>{text}</k:address-data>");
                    inner += &found(&href, &props);
                }
            }
            dav(&inner)
        }
        _ => StatusCode::METHOD_NOT_ALLOWED.into_response(),
    }
}

//! Stand-in servers for tests (feature `testing`): a WebDAV server, an S3 bucket, Google Drive,
//! Microsoft Graph (OneDrive) and Dropbox, each over an in-memory tree of files, on loopback.
//! They speak the parts of each protocol Bragnan uses, check credentials (a password, an access
//! key, or a bearer token accepted by the test's authorization server) and record what they were
//! asked. Never use them outside tests.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::{
    Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use base64::Engine;
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// Accepts a bearer token (the test authorization server's `accepts`).
pub type Check = Arc<dyn Fn(&str) -> bool + Send + Sync>;

#[derive(Clone)]
struct Node {
    parent: Option<String>,
    name: String,
    folder: bool,
    data: Vec<u8>,
    mime: String,
    modified: OffsetDateTime,
    trashed: bool,
}

#[derive(Default)]
struct Inner {
    nodes: HashMap<String, Node>,
    next: u64,
    log: Vec<String>,
    sessions: HashMap<String, (String, String)>,
}

/// An in-memory tree of folders and files, with ids; `root` is the root.
#[derive(Clone)]
pub struct Tree(Arc<Mutex<Inner>>);

impl Default for Tree {
    fn default() -> Self {
        Self::new()
    }
}

impl Tree {
    pub fn new() -> Self {
        let mut inner = Inner::default();
        inner.nodes.insert(
            "root".into(),
            Node {
                parent: None,
                name: String::new(),
                folder: true,
                data: Vec::new(),
                mime: String::new(),
                modified: OffsetDateTime::now_utc(),
                trashed: false,
            },
        );
        Tree(Arc::new(Mutex::new(inner)))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.0.lock().unwrap()
    }

    fn child(inner: &Inner, parent: &str, name: &str) -> Option<String> {
        inner
            .nodes
            .iter()
            .find(|(_, n)| n.parent.as_deref() == Some(parent) && n.name == name && !n.trashed)
            .map(|(id, _)| id.clone())
    }

    fn find_in(inner: &Inner, path: &str) -> Option<String> {
        let mut at = "root".to_owned();
        for seg in path.split('/').filter(|s| !s.is_empty()) {
            at = Self::child(inner, &at, seg)?;
        }
        Some(at)
    }

    fn path_in(inner: &Inner, id: &str) -> String {
        let mut parts = Vec::new();
        let mut at = id.to_owned();
        while let Some(n) = inner.nodes.get(&at) {
            match &n.parent {
                Some(p) => {
                    parts.push(n.name.clone());
                    at = p.clone();
                }
                None => break,
            }
        }
        parts.reverse();
        parts.join("/")
    }

    fn insert(
        inner: &mut Inner,
        parent: &str,
        name: &str,
        folder: bool,
        data: Vec<u8>,
        mime: &str,
    ) -> String {
        inner.next += 1;
        let id = format!("n{}", inner.next);
        inner.nodes.insert(
            id.clone(),
            Node {
                parent: Some(parent.to_owned()),
                name: name.to_owned(),
                folder,
                data,
                mime: mime.to_owned(),
                modified: OffsetDateTime::now_utc(),
                trashed: false,
            },
        );
        id
    }

    fn make_folders(inner: &mut Inner, path: &str) -> String {
        let mut at = "root".to_owned();
        for seg in path.split('/').filter(|s| !s.is_empty()) {
            at = match Self::child(inner, &at, seg) {
                Some(id) => id,
                None => Self::insert(inner, &at, seg, true, Vec::new(), ""),
            };
        }
        at
    }

    /// Writes a file at `path` (folders made as needed); returns its id.
    pub fn put(&self, path: &str, data: &[u8]) -> String {
        self.put_typed(path, data, "application/octet-stream")
    }

    pub fn put_typed(&self, path: &str, data: &[u8], mime: &str) -> String {
        let mut inner = self.lock();
        let parent = Self::make_folders(&mut inner, crate::parent_of(path));
        let name = crate::base_name(path);
        if let Some(id) = Self::child(&inner, &parent, name) {
            let n = inner.nodes.get_mut(&id).unwrap();
            n.data = data.to_vec();
            return id;
        }
        Self::insert(&mut inner, &parent, name, false, data.to_vec(), mime)
    }

    pub fn mkdir(&self, path: &str) -> String {
        Self::make_folders(&mut self.lock(), path)
    }

    /// The id of the item at `path`.
    pub fn id(&self, path: &str) -> Option<String> {
        Self::find_in(&self.lock(), path)
    }

    pub fn read(&self, path: &str) -> Option<Vec<u8>> {
        let inner = self.lock();
        let id = Self::find_in(&inner, path)?;
        inner.nodes.get(&id).filter(|n| !n.folder).map(|n| n.data.clone())
    }

    pub fn exists(&self, path: &str) -> bool {
        self.id(path).is_some()
    }

    /// What the server was asked (`METHOD path`).
    pub fn log(&self) -> Vec<String> {
        self.lock().log.clone()
    }

    fn record(&self, line: String) {
        self.lock().log.push(line);
    }

    fn children(&self, id: &str) -> Vec<(String, Node)> {
        self.lock()
            .nodes
            .iter()
            .filter(|(_, n)| n.parent.as_deref() == Some(id) && !n.trashed)
            .map(|(i, n)| (i.clone(), n.clone()))
            .collect()
    }

    fn all(&self) -> Vec<(String, Node, String)> {
        let inner = self.lock();
        inner
            .nodes
            .iter()
            .filter(|(id, n)| *id != "root" && !n.trashed)
            .map(|(i, n)| (i.clone(), n.clone(), Self::path_in(&inner, i)))
            .collect()
    }

    fn node(&self, id: &str) -> Option<Node> {
        self.lock().nodes.get(id).filter(|n| !n.trashed).cloned()
    }

    fn path(&self, id: &str) -> String {
        Self::path_in(&self.lock(), id)
    }

    fn remove(&self, id: &str) {
        let mut inner = self.lock();
        let mut gone = vec![id.to_owned()];
        while let Some(at) = gone.pop() {
            let kids: Vec<String> = inner
                .nodes
                .iter()
                .filter(|(_, n)| n.parent.as_deref() == Some(at.as_str()))
                .map(|(i, _)| i.clone())
                .collect();
            gone.extend(kids);
            inner.nodes.remove(&at);
        }
    }

    fn update(&self, id: &str, f: impl FnOnce(&mut Node)) {
        if let Some(n) = self.lock().nodes.get_mut(id) {
            f(n);
            n.modified = OffsetDateTime::now_utc();
        }
    }

    /// Creates a file in a folder; with `rename`, a name in use becomes `name 1`, `name 2`…
    fn create(&self, parent: &str, name: &str, data: Vec<u8>, rename: bool) -> Option<String> {
        let mut inner = self.lock();
        let mut candidate = name.to_owned();
        let mut n = 0;
        while Self::child(&inner, parent, &candidate).is_some() {
            if !rename {
                return None;
            }
            n += 1;
            let (stem, ext) = name.rsplit_once('.').map_or((name, ""), |(s, e)| (s, e));
            candidate = if ext.is_empty() {
                format!("{stem} {n}")
            } else {
                format!("{stem} {n}.{ext}")
            };
        }
        Some(Self::insert(
            &mut inner,
            parent,
            &candidate,
            false,
            data,
            "application/octet-stream",
        ))
    }
}

/// A running stand-in.
pub struct StandIn {
    /// What to configure in Bragnan (the drive URL, the endpoint, or the API base).
    pub url: String,
    pub tree: Tree,
}

#[derive(Clone)]
struct St {
    tree: Tree,
    origin: String,
    secret: String,
    check: Option<Check>,
}

async fn serve(router: Router<St>, tree: Tree, secret: &str, check: Option<Check>) -> (String, Tree) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let st = St {
        tree: tree.clone(),
        origin: origin.clone(),
        secret: secret.to_owned(),
        check,
    };
    tokio::spawn(async move {
        let _ = axum::serve(listener, router.with_state(st)).await;
    });
    (origin, tree)
}

fn decode(s: &str) -> String {
    percent_encoding::percent_decode_str(s)
        .decode_utf8_lossy()
        .into_owned()
}

fn query(uri: &Uri) -> HashMap<String, String> {
    url::form_urlencoded::parse(uri.query().unwrap_or_default().as_bytes())
        .into_owned()
        .collect()
}

fn bearer_ok(st: &St, h: &HeaderMap) -> bool {
    let token = h
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    match (token, &st.check) {
        (Some(t), Some(check)) => check(t),
        _ => false,
    }
}

fn rfc3339(t: OffsetDateTime) -> String {
    t.format(&Rfc3339).unwrap()
}

// ── WebDAV ──────────────────────────────────────────────────────────────────

const DAV_ROOT: &str = "/dav/files/ada/";

/// A WebDAV server whose root is `<url>` (`…/dav/files/ada/`), for `user` / `password`.
pub async fn webdav(user: &str, password: &str) -> StandIn {
    let secret = format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(format!("{user}:{password}"))
    );
    let (origin, tree) = serve(Router::new().fallback(dav), Tree::new(), &secret, None).await;
    StandIn {
        url: format!("{origin}{DAV_ROOT}"),
        tree,
    }
}

fn dav_href(path: &str, folder: bool) -> String {
    let mut h = format!("{DAV_ROOT}{}", crate::http::path(path));
    if folder && !path.is_empty() {
        h.push('/');
    }
    h
}

fn dav_response(path: &str, n: &Node) -> String {
    let props = if n.folder {
        "<d:resourcetype><d:collection/></d:resourcetype>".to_owned()
    } else {
        format!(
            "<d:resourcetype/><d:getcontentlength>{}</d:getcontentlength><d:getcontenttype>{}</d:getcontenttype><d:getlastmodified>{}</d:getlastmodified>",
            n.data.len(),
            n.mime,
            httpdate::fmt_http_date(n.modified.into())
        )
    };
    format!(
        "<d:response><d:href>{}</d:href><d:propstat><d:prop>{props}</d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>",
        dav_href(path, n.folder)
    )
}

fn dav_path(st: &St, raw: &str) -> Option<String> {
    let p = match url::Url::parse(raw) {
        Ok(u) if u.origin().ascii_serialization() == st.origin => u.path().to_owned(),
        Ok(_) => return None,
        Err(_) => raw.to_owned(),
    };
    let p = decode(&p);
    let rel = p
        .strip_prefix(DAV_ROOT)
        .or_else(|| (p == DAV_ROOT.trim_end_matches('/')).then_some(""))?;
    Some(rel.trim_matches('/').to_owned())
}

async fn dav(State(st): State<St>, method: Method, uri: Uri, h: HeaderMap, body: Bytes) -> Response {
    if h.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) != Some(st.secret.as_str()) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Some(path) = dav_path(&st, uri.path()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    st.tree.record(format!("{method} {path}"));
    let tree = &st.tree;
    match method.as_str() {
        "PROPFIND" => {
            let Some(id) = tree.id(&path) else {
                return StatusCode::NOT_FOUND.into_response();
            };
            let node = tree.node(&id).unwrap();
            let mut xml =
                String::from(r#"<?xml version="1.0" encoding="utf-8"?><d:multistatus xmlns:d="DAV:">"#);
            xml.push_str(&dav_response(&path, &node));
            if node.folder && h.get("depth").and_then(|v| v.to_str().ok()) == Some("1") {
                for (_, n) in tree.children(&id) {
                    xml.push_str(&dav_response(&crate::join(&path, &n.name), &n));
                }
            }
            xml.push_str("</d:multistatus>");
            (
                StatusCode::MULTI_STATUS,
                [(header::CONTENT_TYPE, "application/xml")],
                xml,
            )
                .into_response()
        }
        "GET" => match tree.read(&path) {
            Some(data) => data.into_response(),
            None => StatusCode::NOT_FOUND.into_response(),
        },
        "PUT" => {
            if h.get(header::IF_NONE_MATCH).is_some() && tree.exists(&path) {
                return StatusCode::PRECONDITION_FAILED.into_response();
            }
            if tree.id(crate::parent_of(&path)).is_none() {
                return StatusCode::CONFLICT.into_response();
            }
            tree.put(&path, &body);
            StatusCode::CREATED.into_response()
        }
        "MOVE" => {
            let Some(to) = h
                .get("destination")
                .and_then(|v| v.to_str().ok())
                .and_then(|d| dav_path(&st, d))
            else {
                return StatusCode::BAD_REQUEST.into_response();
            };
            let Some(id) = tree.id(&path) else {
                return StatusCode::NOT_FOUND.into_response();
            };
            if tree.exists(&to) {
                return StatusCode::PRECONDITION_FAILED.into_response();
            }
            let Some(parent) = tree.id(crate::parent_of(&to)) else {
                return StatusCode::CONFLICT.into_response();
            };
            let name = crate::base_name(&to).to_owned();
            tree.update(&id, |n| {
                n.parent = Some(parent);
                n.name = name;
            });
            StatusCode::CREATED.into_response()
        }
        "DELETE" => match tree.id(&path) {
            Some(id) if !path.is_empty() => {
                tree.remove(&id);
                StatusCode::NO_CONTENT.into_response()
            }
            _ => StatusCode::NOT_FOUND.into_response(),
        },
        _ => StatusCode::METHOD_NOT_ALLOWED.into_response(),
    }
}

// ── S3 ──────────────────────────────────────────────────────────────────────

pub const S3_BUCKET: &str = "drive";

/// An S3 endpoint (path style) with one bucket, [`S3_BUCKET`], for `access_key`. Signatures
/// are not verified, only that the request is signed with that key.
pub async fn s3(access_key: &str) -> StandIn {
    let (origin, tree) = serve(Router::new().fallback(s3_handler), Tree::new(), access_key, None).await;
    StandIn { url: origin, tree }
}

fn s3_xml(status: StatusCode, body: String) -> Response {
    (status, [(header::CONTENT_TYPE, "application/xml")], body).into_response()
}

async fn s3_handler(State(st): State<St>, method: Method, uri: Uri, h: HeaderMap, body: Bytes) -> Response {
    let signed = h
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|a| {
            a.starts_with("AWS4-HMAC-SHA256") && a.contains(&format!("Credential={}/", st.secret))
        });
    if !signed || h.get("x-amz-date").is_none() || h.get("x-amz-content-sha256").is_none() {
        return s3_xml(
            StatusCode::FORBIDDEN,
            "<Error><Code>AccessDenied</Code></Error>".into(),
        );
    }
    let path = decode(uri.path());
    let Some(key) = path.strip_prefix(&format!("/{S3_BUCKET}")) else {
        return s3_xml(
            StatusCode::NOT_FOUND,
            "<Error><Code>NoSuchBucket</Code></Error>".into(),
        );
    };
    let key = key.trim_start_matches('/').to_owned();
    let q = query(&uri);
    st.tree.record(format!("{method} {key}"));
    let tree = &st.tree;
    let missing = || {
        s3_xml(
            StatusCode::NOT_FOUND,
            "<Error><Code>NoSuchKey</Code></Error>".into(),
        )
    };
    match (method.as_str(), key.is_empty()) {
        ("GET", true) if q.get("list-type").map(String::as_str) == Some("2") => {
            let prefix = q.get("prefix").cloned().unwrap_or_default();
            let delimited = q.get("delimiter").map(String::as_str) == Some("/");
            let mut xml = String::from(
                r#"<?xml version="1.0" encoding="UTF-8"?><ListBucketResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/"><IsTruncated>false</IsTruncated>"#,
            );
            let mut prefixes = std::collections::BTreeSet::new();
            let mut files: Vec<(String, Node)> = tree
                .all()
                .into_iter()
                .filter(|(_, n, p)| !n.folder && p.starts_with(&prefix))
                .map(|(_, n, p)| (p, n))
                .collect();
            files.sort_by(|a, b| a.0.cmp(&b.0));
            for (p, n) in files {
                let rest = &p[prefix.len()..];
                if delimited && let Some((dir, _)) = rest.split_once('/') {
                    prefixes.insert(format!("{prefix}{dir}/"));
                    continue;
                }
                xml.push_str(&format!(
                    "<Contents><Key>{}</Key><LastModified>{}</LastModified><Size>{}</Size></Contents>",
                    xml_escape(&p),
                    rfc3339(n.modified),
                    n.data.len()
                ));
            }
            for p in prefixes {
                xml.push_str(&format!(
                    "<CommonPrefixes><Prefix>{}</Prefix></CommonPrefixes>",
                    xml_escape(&p)
                ));
            }
            xml.push_str("</ListBucketResult>");
            s3_xml(StatusCode::OK, xml)
        }
        ("HEAD", false) => match tree.read(&key) {
            Some(d) => (StatusCode::OK, [(header::CONTENT_LENGTH, d.len().to_string())]).into_response(),
            None => StatusCode::NOT_FOUND.into_response(),
        },
        ("GET", false) => tree.read(&key).map_or_else(missing, IntoResponse::into_response),
        ("PUT", false) => {
            if let Some(src) = h.get("x-amz-copy-source").and_then(|v| v.to_str().ok()) {
                let src = decode(src);
                let Some(from) = src.strip_prefix(&format!("/{S3_BUCKET}/")) else {
                    return missing();
                };
                let Some(data) = tree.read(from) else {
                    return missing();
                };
                tree.put(&key, &data);
                return s3_xml(
                    StatusCode::OK,
                    "<CopyObjectResult><ETag>\"x\"</ETag></CopyObjectResult>".into(),
                );
            }
            tree.put(&key, &body);
            StatusCode::OK.into_response()
        }
        ("DELETE", false) => {
            if let Some(id) = tree.id(&key) {
                tree.remove(&id);
            }
            StatusCode::NO_CONTENT.into_response()
        }
        _ => s3_xml(
            StatusCode::BAD_REQUEST,
            "<Error><Code>NotImplemented</Code></Error>".into(),
        ),
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

// ── Google Drive ────────────────────────────────────────────────────────────

/// Google Drive's API (`/drive/v3`, `/upload/drive/v3`) at `<url>`, for tokens `check` accepts.
pub async fn google(check: Check) -> StandIn {
    let (origin, tree) = serve(
        Router::new().fallback(google_handler),
        Tree::new(),
        "",
        Some(check),
    )
    .await;
    StandIn { url: origin, tree }
}

fn google_file(id: &str, n: &Node) -> Value {
    json!({
        "id": id,
        "name": n.name,
        "mimeType": if n.folder { crate::google::FOLDER } else { n.mime.as_str() },
        "size": (!n.folder).then(|| n.data.len().to_string()),
        "modifiedTime": rfc3339(n.modified),
    })
}

/// The first `'…'` literal after `marker` in a Drive query.
fn literal_after(q: &str, marker: &str) -> Option<String> {
    let at = q.find(marker)?;
    let rest = &q[at + marker.len()..];
    let start = rest.find('\'')? + 1;
    let mut out = String::new();
    let mut chars = rest[start..].chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.push(chars.next()?),
            '\'' => return Some(out),
            c => out.push(c),
        }
    }
    None
}

async fn google_handler(
    State(st): State<St>,
    method: Method,
    uri: Uri,
    h: HeaderMap,
    body: Bytes,
) -> Response {
    if !bearer_ok(&st, &h) {
        return (
            StatusCode::UNAUTHORIZED,
            axum::Json(json!({"error": {"code": 401}})),
        )
            .into_response();
    }
    let path = uri.path().to_owned();
    let q = query(&uri);
    st.tree.record(format!("{method} {path}"));
    let tree = &st.tree;
    let not_found = || (StatusCode::NOT_FOUND, axum::Json(json!({"error": {"code": 404}}))).into_response();
    let id_of = |s: &str| {
        if s == "root" {
            "root".to_owned()
        } else {
            s.to_owned()
        }
    };
    match (method.as_str(), path.as_str()) {
        ("GET", "/drive/v3/files") => {
            let query = q.get("q").cloned().unwrap_or_default();
            let files: Vec<Value> = if query.contains("in parents") {
                let parent = id_of(&literal_ab(&query));
                tree.children(&parent)
                    .iter()
                    .map(|(id, n)| google_file(id, n))
                    .collect()
            } else if let Some(name) = literal_after(&query, "name contains") {
                tree.all()
                    .iter()
                    .filter(|(_, n, _)| crate::matches(&n.name, &name))
                    .map(|(id, n, _)| google_file(id, n))
                    .collect()
            } else {
                Vec::new()
            };
            axum::Json(json!({ "files": files })).into_response()
        }
        ("POST", "/upload/drive/v3/files") => {
            let meta: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
            let parent = id_of(meta["parents"][0].as_str().unwrap_or("root"));
            let name = meta["name"].as_str().unwrap_or("untitled").to_owned();
            let sid = format!("s{}", tree.lock().next + 1000);
            tree.lock().sessions.insert(sid.clone(), (parent, name));
            let mut res = StatusCode::OK.into_response();
            res.headers_mut().insert(
                header::LOCATION,
                HeaderValue::from_str(&format!(
                    "{}/upload/drive/v3/files?uploadType=resumable&upload_id={sid}",
                    st.origin
                ))
                .unwrap(),
            );
            res
        }
        ("PUT", "/upload/drive/v3/files") => {
            let Some((parent, name)) = q.get("upload_id").and_then(|s| tree.lock().sessions.remove(s)) else {
                return not_found();
            };
            let id = tree.create(&parent, &name, body.to_vec(), true).unwrap();
            axum::Json(google_file(&id, &tree.node(&id).unwrap())).into_response()
        }
        (m, p) if p.starts_with("/drive/v3/files/") => {
            let rest = &p["/drive/v3/files/".len()..];
            let (id, export) = match rest.strip_suffix("/export") {
                Some(id) => (id_of(id), true),
                None => (id_of(rest), false),
            };
            let Some(node) = tree.node(&id) else {
                return not_found();
            };
            match m {
                "GET" if export => (
                    [(
                        header::CONTENT_TYPE,
                        q.get("mimeType").cloned().unwrap_or_default(),
                    )],
                    node.data,
                )
                    .into_response(),
                "GET" if q.get("alt").map(String::as_str) == Some("media") => {
                    if node.mime.starts_with("application/vnd.google-apps.") {
                        return (StatusCode::FORBIDDEN, axum::Json(json!({"error": {"code": 403}})))
                            .into_response();
                    }
                    node.data.into_response()
                }
                "GET" => axum::Json(google_file(&id, &node)).into_response(),
                "PATCH" => {
                    let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                    tree.update(&id, |n| {
                        if let Some(name) = v["name"].as_str() {
                            n.name = name.to_owned();
                        }
                        if v["trashed"] == json!(true) {
                            n.trashed = true;
                        }
                    });
                    let n = tree.lock().nodes.get(&id).cloned().unwrap();
                    axum::Json(google_file(&id, &n)).into_response()
                }
                _ => StatusCode::METHOD_NOT_ALLOWED.into_response(),
            }
        }
        _ => not_found(),
    }
}

/// The literal before ` in parents`.
fn literal_ab(q: &str) -> String {
    let start = q.find('\'').map(|i| i + 1).unwrap_or(0);
    q[start..].split('\'').next().unwrap_or("root").to_owned()
}

// ── Microsoft Graph (OneDrive) ──────────────────────────────────────────────

/// Microsoft Graph's `/me/drive` at `<url>` (ending with `/v1.0`), for tokens `check` accepts.
/// Downloads go through a pre-authenticated address on the same server.
pub async fn graph(check: Check) -> StandIn {
    let (origin, tree) = serve(
        Router::new().fallback(graph_handler),
        Tree::new(),
        "",
        Some(check),
    )
    .await;
    StandIn {
        url: format!("{origin}/v1.0"),
        tree,
    }
}

fn graph_item(id: &str, n: &Node) -> Value {
    let mut v = json!({
        "id": id,
        "name": n.name,
        "lastModifiedDateTime": rfc3339(n.modified),
    });
    if n.folder {
        v["folder"] = json!({ "childCount": 0 });
    } else {
        v["size"] = json!(n.data.len());
        v["file"] = json!({ "mimeType": n.mime });
    }
    v
}

async fn graph_handler(
    State(st): State<St>,
    method: Method,
    uri: Uri,
    h: HeaderMap,
    body: Bytes,
) -> Response {
    let path = decode(uri.path());
    let tree = &st.tree;
    // Pre-authenticated downloads need no token.
    if let Some(id) = path.strip_prefix("/download/") {
        st.tree.record(format!("{method} /download"));
        return match tree.node(id) {
            Some(n) if h.get(header::AUTHORIZATION).is_none() => n.data.into_response(),
            _ => StatusCode::FORBIDDEN.into_response(),
        };
    }
    if !bearer_ok(&st, &h) {
        return (
            StatusCode::UNAUTHORIZED,
            axum::Json(json!({"error": {"code": "InvalidAuthenticationToken"}})),
        )
            .into_response();
    }
    st.tree.record(format!("{method} {path}"));
    let not_found = || {
        (
            StatusCode::NOT_FOUND,
            axum::Json(json!({"error": {"code": "itemNotFound"}})),
        )
            .into_response()
    };
    let Some(rest) = path.strip_prefix("/v1.0/me/drive/") else {
        return not_found();
    };
    let list = |id: &str| {
        let value: Vec<Value> = tree.children(id).iter().map(|(i, n)| graph_item(i, n)).collect();
        axum::Json(json!({ "value": value })).into_response()
    };
    if method == Method::GET && rest == "root/children" {
        return list("root");
    }
    if let Some(q) = rest
        .strip_prefix("root/search(q='")
        .and_then(|r| r.strip_suffix("')"))
    {
        let q = q.replace("''", "'");
        let value: Vec<Value> = tree
            .all()
            .iter()
            .filter(|(_, n, _)| crate::matches(&n.name, &q))
            .map(|(i, n, _)| graph_item(i, n))
            .collect();
        return axum::Json(json!({ "value": value })).into_response();
    }
    let Some(rest) = rest.strip_prefix("items/") else {
        return not_found();
    };
    // PUT items/{parent}:/{name}:/content
    if method == Method::PUT
        && let Some((parent, tail)) = rest.split_once(":/")
        && let Some(name) = tail.strip_suffix(":/content")
    {
        let parent = if parent == "root" { "root" } else { parent };
        if tree.node(parent).is_none() {
            return not_found();
        }
        let id = tree.create(parent, name, body.to_vec(), true).unwrap();
        return (
            StatusCode::CREATED,
            axum::Json(graph_item(&id, &tree.node(&id).unwrap())),
        )
            .into_response();
    }
    if let Some(id) = rest.strip_suffix("/children") {
        return if tree.node(id).is_some() {
            list(id)
        } else {
            not_found()
        };
    }
    let id = rest;
    let Some(node) = tree.node(id) else {
        return not_found();
    };
    match method.as_str() {
        "GET" => {
            let mut v = graph_item(id, &node);
            if !node.folder {
                v["@microsoft.graph.downloadUrl"] = json!(format!("{}/download/{id}", st.origin));
            }
            axum::Json(v).into_response()
        }
        "PATCH" => {
            let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
            if let Some(name) = v["name"].as_str() {
                let parent = node.parent.clone().unwrap_or_default();
                if Tree::child(&tree.lock(), &parent, name).is_some() {
                    return (
                        StatusCode::CONFLICT,
                        axum::Json(json!({"error": {"code": "nameAlreadyExists"}})),
                    )
                        .into_response();
                }
                let name = name.to_owned();
                tree.update(id, |n| n.name = name);
            }
            axum::Json(graph_item(id, &tree.node(id).unwrap())).into_response()
        }
        "DELETE" => {
            tree.update(id, |n| n.trashed = true);
            StatusCode::NO_CONTENT.into_response()
        }
        _ => StatusCode::METHOD_NOT_ALLOWED.into_response(),
    }
}

// ── Dropbox ─────────────────────────────────────────────────────────────────

/// Dropbox's API and content hosts, both at `<url>`, for tokens `check` accepts.
pub async fn dropbox(check: Check) -> StandIn {
    let (origin, tree) = serve(
        Router::new().fallback(dropbox_handler),
        Tree::new(),
        "",
        Some(check),
    )
    .await;
    StandIn { url: origin, tree }
}

fn dbx_meta(path: &str, n: &Node) -> Value {
    let mut v = json!({
        ".tag": if n.folder { "folder" } else { "file" },
        "name": n.name,
        "path_display": format!("/{path}"),
        "path_lower": format!("/{}", path.to_lowercase()),
        "id": format!("id:{}", path.len()),
    });
    if !n.folder {
        v["size"] = json!(n.data.len());
        v["server_modified"] = json!(rfc3339(n.modified.replace_nanosecond(0).unwrap()));
    }
    v
}

fn dbx_error(summary: &str) -> Response {
    (
        StatusCode::CONFLICT,
        axum::Json(json!({ "error_summary": summary })),
    )
        .into_response()
}

async fn dropbox_handler(State(st): State<St>, uri: Uri, h: HeaderMap, body: Bytes) -> Response {
    if !bearer_ok(&st, &h) {
        return (
            StatusCode::UNAUTHORIZED,
            axum::Json(json!({"error_summary": "expired_access_token/"})),
        )
            .into_response();
    }
    let route = uri.path().to_owned();
    st.tree.record(format!("POST {route}"));
    let tree = &st.tree;
    let arg: Value = match h.get("dropbox-api-arg").and_then(|v| v.to_str().ok()) {
        Some(a) => serde_json::from_str(a).unwrap_or(Value::Null),
        None => serde_json::from_slice(&body).unwrap_or(Value::Null),
    };
    let rel = |k: &str| {
        arg[k]
            .as_str()
            .unwrap_or_default()
            .trim_start_matches('/')
            .to_owned()
    };
    match route.as_str() {
        "/2/files/list_folder" => {
            let Some(id) = tree.id(&rel("path")) else {
                return dbx_error("path/not_found/");
            };
            let path = rel("path");
            let entries: Vec<Value> = tree
                .children(&id)
                .iter()
                .map(|(_, n)| dbx_meta(&crate::join(&path, &n.name), n))
                .collect();
            axum::Json(json!({ "entries": entries, "cursor": "c", "has_more": false })).into_response()
        }
        "/2/files/search_v2" => {
            let q = arg["query"].as_str().unwrap_or_default().to_owned();
            let matches: Vec<Value> = tree
                .all()
                .iter()
                .filter(|(_, n, _)| crate::matches(&n.name, &q))
                .map(|(_, n, p)| json!({ "metadata": { ".tag": "metadata", "metadata": dbx_meta(p, n) } }))
                .collect();
            axum::Json(json!({ "matches": matches, "has_more": false })).into_response()
        }
        "/2/files/download" => {
            let path = rel("path");
            let Some(id) = tree.id(&path) else {
                return dbx_error("path/not_found/");
            };
            let n = tree.node(&id).unwrap();
            let mut res = n.data.clone().into_response();
            let mut meta = dbx_meta(&path, &n);
            meta.as_object_mut().unwrap().remove(".tag");
            res.headers_mut().insert(
                "dropbox-api-result",
                HeaderValue::from_str(&crate::dropbox::header_json(&meta)).unwrap(),
            );
            res
        }
        "/2/files/upload" => {
            let path = rel("path");
            let parent = tree.mkdir(crate::parent_of(&path));
            let id = tree
                .create(
                    &parent,
                    crate::base_name(&path),
                    body.to_vec(),
                    arg["autorename"] == json!(true),
                )
                .unwrap();
            let mut meta = dbx_meta(&tree.path(&id), &tree.node(&id).unwrap());
            meta.as_object_mut().unwrap().remove(".tag");
            axum::Json(meta).into_response()
        }
        "/2/files/move_v2" => {
            let (from, to) = (rel("from_path"), rel("to_path"));
            let Some(id) = tree.id(&from) else {
                return dbx_error("from_lookup/not_found/");
            };
            if tree.exists(&to) {
                return dbx_error("to/conflict/file/");
            }
            let parent = tree.mkdir(crate::parent_of(&to));
            let name = crate::base_name(&to).to_owned();
            tree.update(&id, |n| {
                n.parent = Some(parent);
                n.name = name;
            });
            axum::Json(json!({ "metadata": dbx_meta(&to, &tree.node(&id).unwrap()) })).into_response()
        }
        "/2/files/delete_v2" => {
            let path = rel("path");
            let Some(id) = tree.id(&path) else {
                return dbx_error("path_lookup/not_found/");
            };
            let meta = dbx_meta(&path, &tree.node(&id).unwrap());
            tree.remove(&id);
            axum::Json(json!({ "metadata": meta })).into_response()
        }
        "/2/auth/token/revoke" => axum::Json(Value::Null).into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drive_query_literals_are_read_back() {
        assert_eq!(
            literal_after(r"name contains 'quinn\'s' and trashed = false", "name contains").as_deref(),
            Some("quinn's")
        );
        assert_eq!(literal_ab("'n4' in parents and trashed = false"), "n4");
    }
}

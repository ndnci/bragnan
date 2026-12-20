#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Local and S3-compatible stores. The S3 store talks to a small in-process S3 server that checks
//! every request's SigV4 signature and payload checksum (the signer itself is checked against AWS
//! test vectors in `sigv4`).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use bragnan_storage::sigv4::{self, Credentials};
use bragnan_storage::{LocalStore, ObjectStore, S3Config, S3Store, StoreError, probe, read_all, stage};
use zeroize::Zeroizing;

async fn part(store: &dyn ObjectStore, key: &str, from: u64, to: u64) -> Vec<u8> {
    use futures_util::TryStreamExt;
    let chunks: Vec<_> = store
        .get_range(key, from, to)
        .await
        .unwrap()
        .try_collect()
        .await
        .unwrap();
    chunks.concat()
}

fn scratch() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bragnan-storage-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[tokio::test]
async fn local_store_round_trip_and_limits() {
    let dir = scratch();
    let store = LocalStore::new(dir.join("objects"));
    probe(&store, &dir.join("tmp")).await.unwrap();

    let staged = stage::stage_bytes(&dir.join("tmp"), b"hello world")
        .await
        .unwrap();
    assert_eq!(staged.sha256, sigv4::sha256_hex(b"hello world"));
    store.put("t/1/a.bin", &staged).await.unwrap();
    assert_eq!(store.head("t/1/a.bin").await.unwrap(), Some(11));
    assert_eq!(read_all(&store, "t/1/a.bin", 100).await.unwrap(), b"hello world");
    assert_eq!(part(&store, "t/1/a.bin", 6, 8).await, b"wor");
    assert_eq!(part(&store, "t/1/a.bin", 10, 10).await, b"d");
    assert!(matches!(
        read_all(&store, "t/1/a.bin", 5).await,
        Err(StoreError::TooLarge)
    ));
    store.delete("t/1/a.bin").await.unwrap();
    store.delete("t/1/a.bin").await.unwrap();
    assert_eq!(store.head("t/1/a.bin").await.unwrap(), None);
    assert!(matches!(store.get("t/1/a.bin").await, Err(StoreError::NotFound)));
    assert!(matches!(
        store.put("../escape", &staged).await,
        Err(StoreError::InvalidKey)
    ));
    // No temporary files are left behind.
    let leftovers: Vec<_> = std::fs::read_dir(dir.join("objects/t/1")).unwrap().collect();
    assert!(leftovers.is_empty());

    // Staging refuses more than the limit and removes what it wrote.
    let big = futures_util::stream::iter([Ok::<_, std::io::Error>(Bytes::from(vec![0u8; 10]))]);
    assert!(matches!(
        stage::stage(&dir.join("tmp"), big, 5).await,
        Err(StoreError::TooLarge)
    ));
    staged.discard().await;
    assert_eq!(std::fs::read_dir(dir.join("tmp")).unwrap().count(), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

// ── A tiny S3 server ────────────────────────────────────────────────────────

const AK: &str = "AKTEST";
const SK: &str = "secret-test-key";

#[derive(Default)]
struct Fake {
    objects: HashMap<String, Vec<u8>>,
    uploads: HashMap<String, HashMap<u32, Vec<u8>>>,
    requests: Vec<String>,
}

type Shared = Arc<Mutex<Fake>>;

fn verify(
    method: &Method,
    path: &str,
    query: &HashMap<String, String>,
    headers: &HeaderMap,
    body: &[u8],
) -> bool {
    let Some(auth) = headers.get("authorization").and_then(|v| v.to_str().ok()) else {
        return false;
    };
    let get = |k: &str| {
        headers
            .get(k)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_owned()
    };
    let payload = get("x-amz-content-sha256");
    if payload != "UNSIGNED-PAYLOAD" && payload != sigv4::sha256_hex(body) {
        return false;
    }
    let signed: Vec<String> = auth
        .split("SignedHeaders=")
        .nth(1)
        .and_then(|s| s.split(',').next())
        .unwrap_or_default()
        .split(';')
        .map(str::to_owned)
        .collect();
    let values: Vec<(String, String)> = signed.iter().map(|h| (h.clone(), get(h))).collect();
    let hv: Vec<(&str, &str)> = values.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let q: Vec<(&str, &str)> = query.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let expected = sigv4::authorization(
        &Credentials {
            access_key: AK,
            secret_key: SK,
            region: "test-1",
            service: "s3",
        },
        method.as_str(),
        path,
        &q,
        &hv,
        &payload,
        &get("x-amz-date"),
    );
    expected == auth && signed.contains(&"host".to_owned())
}

async fn handle(
    State(s): State<Shared>,
    method: Method,
    Path(rest): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let path = format!("/{rest}");
    if !verify(&method, &path, &query, &headers, &body) {
        return (
            StatusCode::FORBIDDEN,
            "<Error><Code>SignatureDoesNotMatch</Code></Error>",
        )
            .into_response();
    }
    let mut f = s.lock().unwrap();
    f.requests.push(format!(
        "{method} {}",
        query.keys().cloned().collect::<Vec<_>>().join(",")
    ));
    let key = rest.clone();
    match (method.as_str(), query.get("uploadId"), query.get("partNumber")) {
        ("POST", None, None) if query.contains_key("uploads") => {
            let id = uuid::Uuid::new_v4().to_string();
            f.uploads.insert(id.clone(), HashMap::new());
            format!(
                "<InitiateMultipartUploadResult><UploadId>{id}</UploadId></InitiateMultipartUploadResult>"
            )
            .into_response()
        }
        ("PUT", Some(id), Some(n)) => {
            let n: u32 = n.parse().unwrap();
            f.uploads.get_mut(id).unwrap().insert(n, body.to_vec());
            ([("etag", format!("\"etag-{n}\""))], "").into_response()
        }
        ("POST", Some(id), None) => {
            let parts = f.uploads.remove(id).unwrap();
            let mut numbers: Vec<_> = parts.keys().copied().collect();
            numbers.sort_unstable();
            let all: Vec<u8> = numbers.iter().flat_map(|n| parts[n].clone()).collect();
            f.objects.insert(key, all);
            "<CompleteMultipartUploadResult/>".into_response()
        }
        ("DELETE", Some(id), None) => {
            f.uploads.remove(id);
            StatusCode::NO_CONTENT.into_response()
        }
        ("PUT", None, None) => {
            f.objects.insert(key, body.to_vec());
            StatusCode::OK.into_response()
        }
        ("GET", None, None) | ("HEAD", None, None) => match f.objects.get(&key) {
            Some(o) if method == Method::GET => match headers.get("range").and_then(|r| r.to_str().ok()) {
                Some(r) => {
                    let (from, to) = r.strip_prefix("bytes=").unwrap().split_once('-').unwrap();
                    let (from, to): (usize, usize) = (from.parse().unwrap(), to.parse().unwrap());
                    (StatusCode::PARTIAL_CONTENT, o[from..=to].to_vec()).into_response()
                }
                None => o.clone().into_response(),
            },
            Some(o) => ([("content-length", o.len().to_string())], "").into_response(),
            None => StatusCode::NOT_FOUND.into_response(),
        },
        ("DELETE", None, None) => {
            f.objects.remove(&key);
            StatusCode::NO_CONTENT.into_response()
        }
        _ => StatusCode::BAD_REQUEST.into_response(),
    }
}

async fn fake_s3() -> (String, Shared) {
    let state: Shared = Arc::default();
    let app = Router::new()
        .route("/{*rest}", axum::routing::any(handle))
        .layer(axum::extract::DefaultBodyLimit::disable())
        .with_state(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}"), state)
}

fn config(endpoint: &str, secret: &str) -> S3Config {
    S3Config {
        endpoint: endpoint.into(),
        region: "test-1".into(),
        bucket: "bragnan-files".into(),
        prefix: "instance-a".into(),
        path_style: true,
        access_key: AK.into(),
        secret_key: Zeroizing::new(secret.into()),
        allow_private: true,
    }
}

#[tokio::test]
async fn s3_store_signs_checks_and_streams() {
    let (endpoint, state) = fake_s3().await;
    let dir = scratch();

    // A private endpoint needs the administrator's permission.
    let mut public = config(&endpoint, SK);
    public.allow_private = false;
    assert!(matches!(
        S3Store::connect(public).await,
        Err(StoreError::Refused(_))
    ));

    let store = S3Store::connect(config(&endpoint, SK)).await.unwrap();
    probe(&store, &dir).await.unwrap();

    let staged = stage::stage_bytes(&dir, b"some file").await.unwrap();
    store.put("t/x/file.bin", &staged).await.unwrap();
    assert!(
        state
            .lock()
            .unwrap()
            .objects
            .contains_key("bragnan-files/instance-a/t/x/file.bin")
    );
    assert_eq!(store.head("t/x/file.bin").await.unwrap(), Some(9));
    assert_eq!(read_all(&store, "t/x/file.bin", 100).await.unwrap(), b"some file");
    // A part is asked for with a signed header, and only a part is taken for one.
    assert_eq!(part(&store, "t/x/file.bin", 5, 8).await, b"file");
    store.delete("t/x/file.bin").await.unwrap();
    assert_eq!(store.head("t/x/file.bin").await.unwrap(), None);
    assert!(matches!(
        store.get("t/x/file.bin").await,
        Err(StoreError::NotFound)
    ));

    // Large files go in parts, each with its checksum, then reassemble.
    let big: Vec<u8> = (0..(65 * 1024 * 1024 + 123)).map(|i| (i % 251) as u8).collect();
    let staged_big = stage::stage_bytes(&dir, &big).await.unwrap();
    store.put("t/x/big.bin", &staged_big).await.unwrap();
    assert_eq!(store.head("t/x/big.bin").await.unwrap(), Some(big.len() as u64));
    assert_eq!(read_all(&store, "t/x/big.bin", big.len()).await.unwrap(), big);
    let reqs = state.lock().unwrap().requests.clone();
    assert!(reqs.iter().any(|r| r == "POST uploads"));
    assert_eq!(
        reqs.iter()
            .filter(|r| r.starts_with("PUT ") && r.contains("partNumber"))
            .count(),
        5
    );

    // Wrong credentials: refused with the S3 code, nothing secret in the message.
    let bad = S3Store::connect(config(&endpoint, "wrong")).await.unwrap();
    match bad.put("t/x/y", &staged).await {
        Err(StoreError::Refused(code)) => {
            assert_eq!(code, "SignatureDoesNotMatch");
        }
        other => panic!("{other:?}"),
    }
    staged.discard().await;
    staged_big.discard().await;
    let _ = std::fs::remove_dir_all(&dir);
}

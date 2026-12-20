//! S3-compatible object storage (AWS S3, Cloudflare R2, MinIO, Garage, Backblaze B2, …).
//!
//! - Requests are signed with SigV4 and go through the egress guard (`bragnan-net`): the endpoint
//!   must be public HTTPS unless an administrator allowed a private one (e.g. MinIO on the LAN).
//! - Uploads send the SHA-256 of the content as `x-amz-content-sha256`, so the store rejects a
//!   corrupted body. Files over [`MULTIPART_THRESHOLD`] use multipart uploads, each part with its
//!   own checksum; a failed multipart upload is aborted.
//! - The secret key never leaves this struct: it is not logged, and errors carry only the S3
//!   error code.

use std::time::Duration;

use bragnan_net::{Policy, Url, reqwest};
use futures_util::TryStreamExt;
use time::OffsetDateTime;
use tokio::io::AsyncReadExt;
use zeroize::Zeroizing;

use crate::sigv4::{self, Credentials, EMPTY_SHA256};
use crate::{BoxFuture, ByteStream, ObjectStore, Staged, StoreError, valid_key};

pub const MULTIPART_THRESHOLD: u64 = 64 * 1024 * 1024;
const PART_SIZE: usize = 16 * 1024 * 1024;

#[derive(Clone)]
pub struct S3Config {
    /// e.g. `https://s3.eu-west-3.amazonaws.com`, `https://<account>.r2.cloudflarestorage.com`.
    pub endpoint: String,
    /// e.g. `eu-west-3`; `auto` for R2; anything the server accepts for MinIO (`us-east-1`).
    pub region: String,
    pub bucket: String,
    /// Keys are stored under this prefix (may be empty).
    pub prefix: String,
    /// `https://endpoint/bucket/key` instead of `https://bucket.endpoint/key`.
    pub path_style: bool,
    pub access_key: String,
    pub secret_key: Zeroizing<String>,
    /// Allows a private or loopback endpoint (administrators only).
    pub allow_private: bool,
}

impl std::fmt::Debug for S3Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("S3Config")
            .field("endpoint", &self.endpoint)
            .field("region", &self.region)
            .field("bucket", &self.bucket)
            .field("prefix", &self.prefix)
            .field("path_style", &self.path_style)
            .field("secret_key", &"<redacted>")
            .finish()
    }
}

pub struct S3Store {
    cfg: S3Config,
    /// Scheme, host and port of the bucket, plus the path prefix (`/bucket` in path style).
    base: Url,
    client: reqwest::Client,
}

fn valid_bucket(b: &str) -> bool {
    (3..=63).contains(&b.len())
        && b.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-' || c == b'.')
        && !b.starts_with(['-', '.'])
        && !b.ends_with(['-', '.'])
}

impl S3Store {
    /// Validates the configuration and resolves the endpoint through the egress guard.
    pub async fn connect(cfg: S3Config) -> Result<Self, StoreError> {
        let refused = |m: &str| StoreError::Refused(m.to_owned());
        if !valid_bucket(&cfg.bucket) {
            return Err(refused("invalid bucket name"));
        }
        if cfg.region.is_empty()
            || cfg.region.len() > 64
            || cfg.access_key.is_empty()
            || cfg.secret_key.is_empty()
        {
            return Err(refused("region and credentials are required"));
        }
        if !cfg.prefix.is_empty() && !valid_key(cfg.prefix.trim_end_matches('/')) {
            return Err(refused("invalid prefix"));
        }
        let endpoint = Url::parse(&cfg.endpoint).map_err(|_| refused("invalid endpoint URL"))?;
        if endpoint.path() != "/" || endpoint.query().is_some() || !endpoint.username().is_empty() {
            return Err(refused(
                "the endpoint must be a bare URL such as https://s3.example.com",
            ));
        }
        let mut base = endpoint.clone();
        if cfg.path_style {
            base.set_path(&format!("/{}", cfg.bucket));
        } else {
            let host = endpoint
                .host_str()
                .ok_or_else(|| refused("invalid endpoint URL"))?;
            base.set_host(Some(&format!("{}.{host}", cfg.bucket)))
                .map_err(|_| refused("invalid endpoint URL"))?;
            base.set_path("");
        }
        let policy = if cfg.allow_private {
            Policy::AllowPrivate
        } else {
            Policy::PublicOnly
        };
        let client = bragnan_net::client_for(&base, policy, Duration::from_secs(15 * 60))
            .await
            .map_err(|e| StoreError::Refused(e.to_string()))?;
        Ok(Self { cfg, base, client })
    }

    fn object_path(&self, key: &str) -> Result<String, StoreError> {
        if !valid_key(key) {
            return Err(StoreError::InvalidKey);
        }
        let prefix = self.cfg.prefix.trim_matches('/');
        let full = if prefix.is_empty() {
            key.to_owned()
        } else {
            format!("{prefix}/{key}")
        };
        Ok(format!(
            "{}/{}",
            self.base.path().trim_end_matches('/'),
            sigv4::uri_encode(&full, true)
        ))
    }

    fn host(&self) -> String {
        match (self.base.host_str(), self.base.port()) {
            (Some(h), Some(p)) => format!("{h}:{p}"),
            (Some(h), None) => h.to_owned(),
            _ => String::new(),
        }
    }

    /// Builds a signed request. `extra` headers are signed too.
    fn request(
        &self,
        method: reqwest::Method,
        path: &str,
        query: &[(&str, &str)],
        payload_hash: &str,
        extra: &[(&str, &str)],
    ) -> reqwest::RequestBuilder {
        let now = OffsetDateTime::now_utc();
        let amz_date = format!(
            "{:04}{:02}{:02}T{:02}{:02}{:02}Z",
            now.year(),
            u8::from(now.month()),
            now.day(),
            now.hour(),
            now.minute(),
            now.second()
        );
        let host = self.host();
        let mut headers: Vec<(&str, &str)> = vec![
            ("host", &host),
            ("x-amz-content-sha256", payload_hash),
            ("x-amz-date", &amz_date),
        ];
        headers.extend_from_slice(extra);
        let creds = Credentials {
            access_key: &self.cfg.access_key,
            secret_key: &self.cfg.secret_key,
            region: &self.cfg.region,
            service: "s3",
        };
        let auth = sigv4::authorization(
            &creds,
            method.as_str(),
            path,
            query,
            &headers,
            payload_hash,
            &amz_date,
        );
        let mut url = self.base.clone();
        url.set_path(path);
        // The path is already encoded: keep it as is.
        let url = {
            let mut s = format!("{}://{}{}", url.scheme(), host, path);
            if !query.is_empty() {
                s.push('?');
                s.push_str(
                    &query
                        .iter()
                        .map(|(k, v)| {
                            format!("{}={}", sigv4::uri_encode(k, false), sigv4::uri_encode(v, false))
                        })
                        .collect::<Vec<_>>()
                        .join("&"),
                );
            }
            s
        };
        let mut req = self.client.request(method, url).header("authorization", auth);
        for (k, v) in headers.iter().filter(|(k, _)| *k != "host") {
            req = req.header(*k, *v);
        }
        req
    }

    async fn send(&self, req: reqwest::RequestBuilder) -> Result<reqwest::Response, StoreError> {
        let res = req.send().await.map_err(|e| {
            // reqwest errors may include the URL (never credentials: they are in headers).
            StoreError::Unavailable(if e.is_timeout() {
                "timeout".into()
            } else {
                "connection failed".into()
            })
        })?;
        let status = res.status();
        if status.is_success() {
            return Ok(res);
        }
        if status == reqwest::StatusCode::NOT_FOUND {
            return Err(StoreError::NotFound);
        }
        let body = res.text().await.unwrap_or_default();
        let code = xml_value(&body, "Code").unwrap_or_else(|| status.as_u16().to_string());
        if status.is_server_error() || status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            Err(StoreError::Unavailable(code))
        } else {
            Err(StoreError::Refused(code))
        }
    }

    async fn put_single(&self, path: &str, staged: &Staged) -> Result<(), StoreError> {
        let file = tokio::fs::File::open(&staged.path)
            .await
            .map_err(|e| StoreError::Unavailable(format!("staged file: {e}")))?;
        let body = reqwest::Body::wrap_stream(tokio_util::io::ReaderStream::new(file));
        let len = staged.size.to_string();
        let req = self
            .request(
                reqwest::Method::PUT,
                path,
                &[],
                &staged.sha256,
                &[("content-length", &len)],
            )
            .body(body);
        self.send(req).await.map(drop)
    }

    async fn put_multipart(&self, path: &str, staged: &Staged) -> Result<(), StoreError> {
        let res = self
            .send(self.request(reqwest::Method::POST, path, &[("uploads", "")], EMPTY_SHA256, &[]))
            .await?;
        let body = res
            .text()
            .await
            .map_err(|_| StoreError::Unavailable("read response".into()))?;
        let upload_id =
            xml_value(&body, "UploadId").ok_or_else(|| StoreError::Refused("no UploadId".into()))?;
        let result = self.upload_parts(path, &upload_id, staged).await;
        if result.is_err() {
            let abort = self.request(
                reqwest::Method::DELETE,
                path,
                &[("uploadId", &upload_id)],
                EMPTY_SHA256,
                &[],
            );
            let _ = self.send(abort).await;
        }
        result
    }

    async fn upload_parts(&self, path: &str, upload_id: &str, staged: &Staged) -> Result<(), StoreError> {
        let mut file = tokio::fs::File::open(&staged.path)
            .await
            .map_err(|e| StoreError::Unavailable(format!("staged file: {e}")))?;
        let mut etags = Vec::new();
        let mut buf = vec![0u8; PART_SIZE];
        let mut number = 0u32;
        loop {
            let mut filled = 0;
            while filled < PART_SIZE {
                let n = file
                    .read(&mut buf[filled..])
                    .await
                    .map_err(|e| StoreError::Unavailable(format!("staged file: {e}")))?;
                if n == 0 {
                    break;
                }
                filled += n;
            }
            if filled == 0 {
                break;
            }
            number += 1;
            let part = bytes::Bytes::copy_from_slice(&buf[..filled]);
            let hash = sigv4::sha256_hex(&part);
            let n = number.to_string();
            let len = filled.to_string();
            let req = self
                .request(
                    reqwest::Method::PUT,
                    path,
                    &[("partNumber", &n), ("uploadId", upload_id)],
                    &hash,
                    &[("content-length", &len)],
                )
                .body(part);
            let res = self.send(req).await?;
            let etag = res
                .headers()
                .get("etag")
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| StoreError::Refused("no ETag".into()))?
                .to_owned();
            etags.push((number, etag));
            if filled < PART_SIZE {
                break;
            }
        }
        let mut xml = String::from("<CompleteMultipartUpload>");
        for (n, etag) in &etags {
            xml.push_str(&format!(
                "<Part><PartNumber>{n}</PartNumber><ETag>{}</ETag></Part>",
                xml_escape(etag)
            ));
        }
        xml.push_str("</CompleteMultipartUpload>");
        let hash = sigv4::sha256_hex(xml.as_bytes());
        let req = self
            .request(
                reqwest::Method::POST,
                path,
                &[("uploadId", upload_id)],
                &hash,
                &[],
            )
            .body(xml);
        let res = self.send(req).await?;
        // S3 may answer 200 with an error document.
        let body = res.text().await.unwrap_or_default();
        if body.contains("<Error>") {
            return Err(StoreError::Unavailable(
                xml_value(&body, "Code").unwrap_or_else(|| "complete failed".into()),
            ));
        }
        Ok(())
    }
}

fn xml_value(body: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let start = body.find(&open)? + open.len();
    let end = body[start..].find(&format!("</{tag}>"))? + start;
    let v = &body[start..end];
    (!v.is_empty() && v.len() <= 1024).then(|| v.to_owned())
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

impl ObjectStore for S3Store {
    fn kind(&self) -> &'static str {
        "s3"
    }

    fn put<'a>(&'a self, key: &'a str, staged: &'a Staged) -> BoxFuture<'a, Result<(), StoreError>> {
        Box::pin(async move {
            let path = self.object_path(key)?;
            if staged.size > MULTIPART_THRESHOLD {
                self.put_multipart(&path, staged).await
            } else {
                self.put_single(&path, staged).await
            }
        })
    }

    fn get<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<ByteStream, StoreError>> {
        Box::pin(async move {
            let path = self.object_path(key)?;
            let res = self
                .send(self.request(reqwest::Method::GET, &path, &[], EMPTY_SHA256, &[]))
                .await?;
            let stream: ByteStream = Box::pin(res.bytes_stream().map_err(std::io::Error::other));
            Ok(stream)
        })
    }

    fn get_range<'a>(
        &'a self,
        key: &'a str,
        from: u64,
        to: u64,
    ) -> BoxFuture<'a, Result<ByteStream, StoreError>> {
        Box::pin(async move {
            let path = self.object_path(key)?;
            let range = format!("bytes={from}-{to}");
            let res = self
                .send(self.request(
                    reqwest::Method::GET,
                    &path,
                    &[],
                    EMPTY_SHA256,
                    &[("range", &range)],
                ))
                .await?;
            // A server that ignores the range would send the beginning of the file instead.
            if res.status() != reqwest::StatusCode::PARTIAL_CONTENT {
                return Err(StoreError::Refused(
                    "the store does not give parts of a file".into(),
                ));
            }
            let stream: ByteStream = Box::pin(res.bytes_stream().map_err(std::io::Error::other));
            Ok(stream)
        })
    }

    fn head<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Option<u64>, StoreError>> {
        Box::pin(async move {
            let path = self.object_path(key)?;
            match self
                .send(self.request(reqwest::Method::HEAD, &path, &[], EMPTY_SHA256, &[]))
                .await
            {
                Ok(res) => Ok(res
                    .headers()
                    .get("content-length")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.parse().ok())),
                Err(StoreError::NotFound) => Ok(None),
                Err(e) => Err(e),
            }
        })
    }

    fn delete<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), StoreError>> {
        Box::pin(async move {
            let path = self.object_path(key)?;
            match self
                .send(self.request(reqwest::Method::DELETE, &path, &[], EMPTY_SHA256, &[]))
                .await
            {
                Ok(_) | Err(StoreError::NotFound) => Ok(()),
                Err(e) => Err(e),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buckets_and_xml() {
        assert!(valid_bucket("my-bucket.files"));
        assert!(!valid_bucket("My_Bucket"));
        assert!(!valid_bucket("-x-"));
        assert_eq!(
            xml_value("<a><UploadId>abc</UploadId></a>", "UploadId").as_deref(),
            Some("abc")
        );
        assert_eq!(xml_value("<a/>", "Code"), None);
        assert!(
            !format!(
                "{:?}",
                S3Config {
                    endpoint: "https://s3.example.com".into(),
                    region: "auto".into(),
                    bucket: "b".into(),
                    prefix: String::new(),
                    path_style: true,
                    access_key: "AK".into(),
                    secret_key: Zeroizing::new("very-secret".into()),
                    allow_private: false,
                }
            )
            .contains("very-secret")
        );
    }
}

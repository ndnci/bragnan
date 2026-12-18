//! A person's own S3-compatible bucket (AWS S3, R2, MinIO, Garage, B2…), signed with SigV4.
//! Items are keys below an optional prefix; folders are the common prefixes of a `/` delimiter
//! (`ListObjectsV2`). Renaming a file copies it (`CopyObject`) then deletes the original;
//! folders are neither renamed nor deleted (S3 has none: they are only shared key prefixes).

use bragnan_net::reqwest::{self, Method};
use bragnan_storage::Staged;
use bragnan_storage::sigv4::{self, Credentials, EMPTY_SHA256};
use time::OffsetDateTime;
use zeroize::Zeroizing;

use crate::http::{self, Http};
use crate::{
    BoxFuture, Download, DriveError, Entry, Listing, MAX_ENTRIES, MAX_MATCHES, Remote, base_name, join,
    matches, parent_of,
};

/// Pages a listing or a search reads at most (1000 keys each).
const PAGES: usize = 5;

#[derive(Clone)]
pub struct Config {
    pub endpoint: String,
    pub region: String,
    pub bucket: String,
    pub prefix: String,
    pub path_style: bool,
    pub access_key: String,
    pub secret_key: Zeroizing<String>,
}

pub struct S3 {
    http: Http,
    cfg: Config,
    /// `/bucket` in path style, else empty.
    bucket_path: String,
    host: String,
}

pub(crate) fn valid_bucket(b: &str) -> bool {
    (3..=63).contains(&b.len())
        && b.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-' || c == b'.')
        && !b.starts_with(['-', '.'])
        && !b.ends_with(['-', '.'])
}

fn amz_date(now: OffsetDateTime) -> String {
    format!(
        "{:04}{:02}{:02}T{:02}{:02}{:02}Z",
        now.year(),
        u8::from(now.month()),
        now.day(),
        now.hour(),
        now.minute(),
        now.second()
    )
}

impl S3 {
    pub async fn connect(cfg: Config, allow_private: bool) -> Result<Self, DriveError> {
        if !valid_bucket(&cfg.bucket) || cfg.region.is_empty() || cfg.access_key.is_empty() {
            return Err(DriveError::Refused("configuration".into()));
        }
        let endpoint = bragnan_net::validate_url(&cfg.endpoint).map_err(|_| DriveError::NotAllowed)?;
        if endpoint.path() != "/" || endpoint.query().is_some() {
            return Err(DriveError::NotAllowed);
        }
        let mut base = endpoint.clone();
        let bucket_path = if cfg.path_style {
            format!("/{}", cfg.bucket)
        } else {
            let host = endpoint.host_str().ok_or(DriveError::NotAllowed)?;
            base.set_host(Some(&format!("{}.{host}", cfg.bucket)))
                .map_err(|_| DriveError::NotAllowed)?;
            String::new()
        };
        let http = Http::new(base.as_str(), http::user_policy(allow_private)).await?;
        let host = match (http.base.host_str(), http.base.port()) {
            (Some(h), Some(p)) => format!("{h}:{p}"),
            (Some(h), None) => h.to_owned(),
            _ => return Err(DriveError::NotAllowed),
        };
        Ok(S3 {
            http,
            cfg,
            bucket_path,
            host,
        })
    }

    fn prefix(&self) -> String {
        let p = self.cfg.prefix.trim_matches('/');
        if p.is_empty() {
            String::new()
        } else {
            format!("{p}/")
        }
    }

    fn key(&self, item: &str) -> String {
        format!("{}{item}", self.prefix())
    }

    /// A signed request. `path` is already encoded; `extra` headers are signed too.
    fn request(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, &str)],
        payload_hash: &str,
        extra: &[(&str, &str)],
    ) -> reqwest::RequestBuilder {
        let date = amz_date(OffsetDateTime::now_utc());
        let mut headers: Vec<(&str, &str)> = vec![
            ("host", &self.host),
            ("x-amz-content-sha256", payload_hash),
            ("x-amz-date", &date),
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
            &date,
        );
        let mut url = format!("{}://{}{path}", self.http.base.scheme(), self.host);
        if !query.is_empty() {
            url.push('?');
            url.push_str(
                &query
                    .iter()
                    .map(|(k, v)| format!("{}={}", sigv4::uri_encode(k, false), sigv4::uri_encode(v, false)))
                    .collect::<Vec<_>>()
                    .join("&"),
            );
        }
        let mut req = self
            .http
            .client
            .request(method, url)
            .header("authorization", auth);
        for (k, v) in headers.iter().filter(|(k, _)| *k != "host") {
            req = req.header(*k, *v);
        }
        req
    }

    fn object_path(&self, key: &str) -> String {
        format!("{}/{}", self.bucket_path, sigv4::uri_encode(key, true))
    }

    async fn send(&self, req: reqwest::RequestBuilder) -> Result<reqwest::Response, DriveError> {
        let res = self.http.send(req).await?;
        let s = res.status().as_u16();
        if res.status().is_success() {
            return Ok(res);
        }
        Err(match s {
            401 | 403 => DriveError::Refused(s.to_string()),
            _ => http::status_error(s),
        })
    }

    /// Lists keys below `prefix`, with or without the `/` delimiter, for at most [`PAGES`] pages.
    async fn list_keys(&self, prefix: &str, delimited: bool) -> Result<(Vec<Entry>, bool), DriveError> {
        let mut out = Vec::new();
        let mut token: Option<String> = None;
        let base = self.prefix();
        for _ in 0..PAGES {
            let mut query: Vec<(&str, &str)> = vec![("list-type", "2"), ("prefix", prefix)];
            if delimited {
                query.push(("delimiter", "/"));
            }
            if let Some(t) = &token {
                query.push(("continuation-token", t));
            }
            let path = format!("{}/", self.bucket_path);
            let res = self
                .send(self.request(Method::GET, &path, &query, EMPTY_SHA256, &[]))
                .await?;
            let page = parse_list(&http::text(res).await?)?;
            for (key, size, modified) in page.objects {
                let Some(id) = key.strip_prefix(&base) else {
                    continue;
                };
                // Folder markers (`photos/`) made by consoles.
                if id.is_empty() || id.ends_with('/') || !crate::valid_item(crate::Kind::S3, id) {
                    continue;
                }
                out.push(Entry {
                    id: id.to_owned(),
                    name: base_name(id).to_owned(),
                    folder: false,
                    size: Some(size),
                    mime: None,
                    modified,
                });
            }
            for p in page.prefixes {
                let Some(id) = p.strip_prefix(&base).map(|s| s.trim_end_matches('/')) else {
                    continue;
                };
                if id.is_empty() || !crate::valid_item(crate::Kind::S3, id) {
                    continue;
                }
                out.push(Entry {
                    id: id.to_owned(),
                    name: base_name(id).to_owned(),
                    folder: true,
                    size: None,
                    mime: None,
                    modified: None,
                });
            }
            match page.next {
                Some(next) => token = Some(next),
                None => return Ok((out, false)),
            }
        }
        Ok((out, true))
    }

    async fn exists(&self, key: &str) -> Result<bool, DriveError> {
        match self
            .send(self.request(Method::HEAD, &self.object_path(key), &[], EMPTY_SHA256, &[]))
            .await
        {
            Ok(_) => Ok(true),
            Err(DriveError::NotFound) => Ok(false),
            Err(e) => Err(e),
        }
    }
}

struct Page {
    objects: Vec<(String, i64, Option<OffsetDateTime>)>,
    prefixes: Vec<String>,
    next: Option<String>,
}

fn parse_list(xml: &str) -> Result<Page, DriveError> {
    let doc = roxmltree::Document::parse_with_options(
        xml,
        roxmltree::ParsingOptions {
            allow_dtd: false,
            nodes_limit: 200_000,
            ..roxmltree::ParsingOptions::default()
        },
    )
    .map_err(|_| DriveError::Invalid)?;
    let root = doc.root_element();
    if root.tag_name().name() == "Error" {
        return Err(DriveError::Unavailable("list".into()));
    }
    let child_text = |n: roxmltree::Node, name: &str| {
        n.children()
            .find(|c| c.is_element() && c.tag_name().name() == name)
            .and_then(|c| c.text())
            .map(str::to_owned)
    };
    let mut page = Page {
        objects: Vec::new(),
        prefixes: Vec::new(),
        next: None,
    };
    for n in root.children().filter(roxmltree::Node::is_element) {
        match n.tag_name().name() {
            "Contents" => {
                if let Some(key) = child_text(n, "Key") {
                    let size = child_text(n, "Size").and_then(|s| s.parse().ok()).unwrap_or(0);
                    let modified = child_text(n, "LastModified").and_then(|t| {
                        OffsetDateTime::parse(&t, &time::format_description::well_known::Rfc3339).ok()
                    });
                    page.objects.push((key, size, modified));
                }
            }
            "CommonPrefixes" => page.prefixes.extend(child_text(n, "Prefix")),
            _ => {}
        }
    }
    if child_text(root, "IsTruncated").as_deref() == Some("true") {
        page.next = child_text(root, "NextContinuationToken");
    }
    Ok(page)
}

impl Remote for S3 {
    fn list<'a>(&'a self, folder: &'a str) -> BoxFuture<'a, Result<Listing, DriveError>> {
        Box::pin(async move {
            let prefix = if folder.is_empty() {
                self.prefix()
            } else {
                format!("{}/", self.key(folder))
            };
            let (entries, truncated) = self.list_keys(&prefix, true).await?;
            Ok(Listing::finish(entries, truncated, MAX_ENTRIES))
        })
    }

    fn search<'a>(&'a self, query: &'a str) -> BoxFuture<'a, Result<Listing, DriveError>> {
        Box::pin(async move {
            let (keys, truncated) = self.list_keys(&self.prefix(), false).await?;
            let found: Vec<Entry> = keys.into_iter().filter(|e| matches(&e.name, query)).collect();
            Ok(Listing::finish(found, truncated, MAX_MATCHES))
        })
    }

    fn download<'a>(&'a self, item: &'a str) -> BoxFuture<'a, Result<Download, DriveError>> {
        Box::pin(async move {
            if item.is_empty() {
                return Err(DriveError::Unsupported("folder"));
            }
            let res = self
                .send(self.request(
                    Method::GET,
                    &self.object_path(&self.key(item)),
                    &[],
                    EMPTY_SHA256,
                    &[],
                ))
                .await?;
            Ok(Download {
                entry: Entry {
                    id: item.to_owned(),
                    name: base_name(item).to_owned(),
                    folder: false,
                    size: http::content_length(&res),
                    mime: None,
                    modified: None,
                },
                body: http::stream(res),
            })
        })
    }

    fn upload<'a>(
        &'a self,
        folder: &'a str,
        name: &'a str,
        staged: &'a Staged,
    ) -> BoxFuture<'a, Result<Entry, DriveError>> {
        Box::pin(async move {
            // A single PUT takes up to 5 GB.
            if staged.size > 5 * 1024 * 1024 * 1024 {
                return Err(DriveError::TooLarge);
            }
            let id = join(folder, name);
            let key = self.key(&id);
            if self.exists(&key).await? {
                return Err(DriveError::Exists);
            }
            let len = staged.size.to_string();
            let req = self
                .request(
                    Method::PUT,
                    &self.object_path(&key),
                    &[],
                    &staged.sha256,
                    &[("content-length", &len)],
                )
                .body(http::file_body(staged).await?);
            self.send(req).await?;
            Ok(Entry {
                name: name.to_owned(),
                id,
                folder: false,
                size: Some(staged.size as i64),
                mime: None,
                modified: Some(OffsetDateTime::now_utc()),
            })
        })
    }

    fn rename<'a>(&'a self, item: &'a str, name: &'a str) -> BoxFuture<'a, Result<Entry, DriveError>> {
        Box::pin(async move {
            let from = self.key(item);
            if item.is_empty() || !self.exists(&from).await? {
                // A folder is only a shared prefix: it cannot be renamed.
                return Err(DriveError::Unsupported("folder"));
            }
            let id = join(parent_of(item), name);
            let to = self.key(&id);
            if self.exists(&to).await? {
                return Err(DriveError::Exists);
            }
            let source = format!("/{}/{}", self.cfg.bucket, sigv4::uri_encode(&from, true));
            let res = self
                .send(self.request(
                    Method::PUT,
                    &self.object_path(&to),
                    &[],
                    EMPTY_SHA256,
                    &[("x-amz-copy-source", &source)],
                ))
                .await?;
            // A copy can fail after its 200 answer has started: the error is then in the body.
            if http::text(res).await?.contains("<Error>") {
                return Err(DriveError::Unavailable("copy".into()));
            }
            self.send(self.request(Method::DELETE, &self.object_path(&from), &[], EMPTY_SHA256, &[]))
                .await?;
            Ok(Entry {
                name: name.to_owned(),
                id,
                folder: false,
                size: None,
                mime: None,
                modified: Some(OffsetDateTime::now_utc()),
            })
        })
    }

    fn delete<'a>(&'a self, item: &'a str) -> BoxFuture<'a, Result<(), DriveError>> {
        Box::pin(async move {
            let key = self.key(item);
            if item.is_empty() || !self.exists(&key).await? {
                return Err(DriveError::Unsupported("folder"));
            }
            self.send(self.request(Method::DELETE, &self.object_path(&key), &[], EMPTY_SHA256, &[]))
                .await
                .map(drop)
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn listings_are_parsed() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<ListBucketResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/">
  <Name>b</Name><Prefix>me/</Prefix><IsTruncated>true</IsTruncated>
  <NextContinuationToken>abc=</NextContinuationToken>
  <Contents><Key>me/notes.txt</Key><LastModified>2026-12-01T10:00:00.000Z</LastModified><Size>12</Size></Contents>
  <CommonPrefixes><Prefix>me/photos/</Prefix></CommonPrefixes>
</ListBucketResult>"#;
        let p = parse_list(xml).unwrap();
        assert_eq!(p.objects.len(), 1);
        assert_eq!(p.objects[0].0, "me/notes.txt");
        assert_eq!(p.objects[0].1, 12);
        assert!(p.objects[0].2.is_some());
        assert_eq!(p.prefixes, ["me/photos/"]);
        assert_eq!(p.next.as_deref(), Some("abc="));
        assert!(parse_list("<Error><Code>AccessDenied</Code></Error>").is_err());
    }

    #[test]
    fn buckets_are_checked() {
        assert!(valid_bucket("my-files"));
        assert!(!valid_bucket("My_Files"));
    }
}

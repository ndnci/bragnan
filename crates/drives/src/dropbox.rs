//! Dropbox (API v2). Items are paths from the root, as Dropbox shows them (`Docs/Plan.pdf`; the
//! API writes them with a leading `/`).
//!
//! - RPC calls go to `api.dropboxapi.com` with a JSON body; downloads and uploads to
//!   `content.dropboxapi.com` with their arguments in the `Dropbox-API-Arg` header, where every
//!   character outside ASCII is written `\uXXXX` (an HTTP header carries ASCII only).
//! - Uploads are single requests (150 MiB at most, Dropbox's limit); a name already used gets a
//!   new name (`autorename`).
//! - Deleting keeps the file in Dropbox's deleted files for a while.

use bragnan_net::reqwest::{self, header};
use bragnan_storage::Staged;
use serde_json::{Value, json};
use time::OffsetDateTime;
use zeroize::Zeroizing;

use crate::http::{self, Http};
use crate::{
    BoxFuture, Download, DriveError, Entry, Listing, MAX_ENTRIES, MAX_MATCHES, Remote, join, parent_of,
};

/// Dropbox's limit for `files/upload`.
pub const MAX_SIMPLE_UPLOAD: u64 = 150 * 1024 * 1024;
const PAGES: usize = 5;

pub struct Dropbox {
    api: Http,
    content: Http,
    token: Zeroizing<String>,
}

/// JSON with every character outside ASCII escaped, for the `Dropbox-API-Arg` header.
pub(crate) fn header_json(v: &Value) -> String {
    let mut out = String::new();
    for c in v.to_string().chars() {
        if c.is_ascii() && c != '\u{7f}' {
            out.push(c);
        } else {
            let mut buf = [0u16; 2];
            for unit in c.encode_utf16(&mut buf) {
                out.push_str(&format!("\\u{unit:04x}"));
            }
        }
    }
    out
}

fn api_path(item: &str) -> String {
    if item.is_empty() {
        String::new()
    } else {
        format!("/{item}")
    }
}

fn entry(v: &Value) -> Option<Entry> {
    let tag = v[".tag"].as_str()?;
    if !matches!(tag, "file" | "folder") {
        return None;
    }
    let id = v["path_display"].as_str()?.trim_start_matches('/').to_owned();
    if id.is_empty() || !crate::valid_item(crate::Kind::Dropbox, &id) {
        return None;
    }
    let folder = tag == "folder";
    Some(Entry {
        name: v["name"].as_str()?.chars().take(255).collect(),
        id,
        folder,
        size: v["size"].as_i64(),
        mime: None,
        modified: v["server_modified"]
            .as_str()
            .and_then(|t| OffsetDateTime::parse(t, &time::format_description::well_known::Rfc3339).ok()),
    })
}

impl Dropbox {
    pub async fn connect(api: &str, content: &str, token: Zeroizing<String>) -> Result<Self, DriveError> {
        Ok(Dropbox {
            api: Http::new(api, http::api_policy(api)).await?,
            content: Http::new(content, http::api_policy(content)).await?,
            token,
        })
    }

    async fn send(&self, req: reqwest::RequestBuilder) -> Result<reqwest::Response, DriveError> {
        let res = self.api.send(req).await?;
        let s = res.status().as_u16();
        match s {
            200..=299 => Ok(res),
            401 => Err(DriveError::NeedsSignIn),
            // Endpoint errors: `error_summary` says what (`path/not_found/..`, `to/conflict/..`).
            409 => {
                let v = http::json(res).await.unwrap_or(Value::Null);
                let summary = v["error_summary"].as_str().unwrap_or_default();
                Err(if summary.contains("not_found") {
                    DriveError::NotFound
                } else if summary.contains("conflict") {
                    DriveError::Exists
                } else {
                    DriveError::Refused(summary.chars().take(60).collect())
                })
            }
            403 => Err(DriveError::Refused("403".into())),
            _ => Err(http::status_error(s)),
        }
    }

    async fn rpc(&self, route: &str, body: Value) -> Result<Value, DriveError> {
        let req = self
            .api
            .client
            .post(self.api.url(&format!("/2/{route}")))
            .bearer_auth(self.token.as_str())
            .json(&body);
        http::json(self.send(req).await?).await
    }

    /// Revokes the access token and its refresh token (`auth/token/revoke`).
    pub async fn revoke(&self) -> Result<(), DriveError> {
        let req = self
            .api
            .client
            .post(self.api.url("/2/auth/token/revoke"))
            .bearer_auth(self.token.as_str())
            .header(header::CONTENT_TYPE, "application/json")
            .body("null");
        self.send(req).await.map(drop)
    }
}

impl Remote for Dropbox {
    fn list<'a>(&'a self, folder: &'a str) -> BoxFuture<'a, Result<Listing, DriveError>> {
        Box::pin(async move {
            let mut out = Vec::new();
            let mut v = self
                .rpc(
                    "files/list_folder",
                    json!({ "path": api_path(folder), "limit": 1000 }),
                )
                .await?;
            for page in 0..PAGES {
                out.extend(v["entries"].as_array().into_iter().flatten().filter_map(entry));
                let more = v["has_more"].as_bool() == Some(true);
                let cursor = v["cursor"].as_str().map(str::to_owned);
                match (more, cursor) {
                    (true, Some(c)) if page + 1 < PAGES => {
                        v = self
                            .rpc("files/list_folder/continue", json!({ "cursor": c }))
                            .await?;
                    }
                    (true, _) => return Ok(Listing::finish(out, true, MAX_ENTRIES)),
                    _ => break,
                }
            }
            Ok(Listing::finish(out, false, MAX_ENTRIES))
        })
    }

    fn search<'a>(&'a self, query: &'a str) -> BoxFuture<'a, Result<Listing, DriveError>> {
        Box::pin(async move {
            let v = self
                .rpc(
                    "files/search_v2",
                    json!({ "query": query, "options": { "max_results": MAX_MATCHES, "filename_only": true } }),
                )
                .await?;
            let found = v["matches"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|m| entry(&m["metadata"]["metadata"]))
                .collect();
            Ok(Listing::finish(
                found,
                v["has_more"].as_bool() == Some(true),
                MAX_MATCHES,
            ))
        })
    }

    fn download<'a>(&'a self, item: &'a str) -> BoxFuture<'a, Result<Download, DriveError>> {
        Box::pin(async move {
            if item.is_empty() {
                return Err(DriveError::Unsupported("folder"));
            }
            let req = self
                .content
                .client
                .post(self.content.url("/2/files/download"))
                .bearer_auth(self.token.as_str())
                .header("dropbox-api-arg", header_json(&json!({ "path": api_path(item) })));
            let res = self.send(req).await?;
            let meta: Value = res
                .headers()
                .get("dropbox-api-result")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| serde_json::from_str(v).ok())
                .ok_or(DriveError::Invalid)?;
            let mut meta = meta;
            meta[".tag"] = json!("file");
            let entry = entry(&meta).ok_or(DriveError::Invalid)?;
            Ok(Download {
                entry,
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
            if staged.size > MAX_SIMPLE_UPLOAD {
                return Err(DriveError::TooLarge);
            }
            let arg = json!({ "path": api_path(&join(folder, name)), "mode": "add", "autorename": true });
            let req = self
                .content
                .client
                .post(self.content.url("/2/files/upload"))
                .bearer_auth(self.token.as_str())
                .header("dropbox-api-arg", header_json(&arg))
                .header(header::CONTENT_TYPE, "application/octet-stream")
                .header(header::CONTENT_LENGTH, staged.size)
                .body(http::file_body(staged).await?);
            let mut v = http::json(self.send(req).await?).await?;
            v[".tag"] = json!("file");
            entry(&v).ok_or(DriveError::Invalid)
        })
    }

    fn rename<'a>(&'a self, item: &'a str, name: &'a str) -> BoxFuture<'a, Result<Entry, DriveError>> {
        Box::pin(async move {
            if item.is_empty() {
                return Err(DriveError::Unsupported("root"));
            }
            let to = join(parent_of(item), name);
            let v = self
                .rpc(
                    "files/move_v2",
                    json!({ "from_path": api_path(item), "to_path": api_path(&to), "autorename": false }),
                )
                .await?;
            entry(&v["metadata"]).ok_or(DriveError::Invalid)
        })
    }

    fn delete<'a>(&'a self, item: &'a str) -> BoxFuture<'a, Result<(), DriveError>> {
        Box::pin(async move {
            if item.is_empty() {
                return Err(DriveError::Unsupported("root"));
            }
            self.rpc("files/delete_v2", json!({ "path": api_path(item) }))
                .await
                .map(drop)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_arguments_are_ascii() {
        let h = header_json(&json!({ "path": "/Été/😀.txt" }));
        assert!(h.is_ascii(), "{h}");
        assert_eq!(h, r#"{"path":"/\u00c9t\u00e9/\ud83d\ude00.txt"}"#);
        let back: Value = serde_json::from_str(&h).unwrap_or(Value::Null);
        assert_eq!(back["path"], "/Été/😀.txt");
    }

    #[test]
    fn metadata_becomes_entries() {
        let f = entry(
            &json!({".tag": "file", "name": "a.txt", "path_display": "/Docs/a.txt",
            "size": 3, "server_modified": "2026-12-01T10:00:00Z"}),
        );
        assert!(f.is_some_and(|f| f.id == "Docs/a.txt" && !f.folder));
        assert!(entry(&json!({".tag": "deleted", "name": "x", "path_display": "/x"})).is_none());
    }
}

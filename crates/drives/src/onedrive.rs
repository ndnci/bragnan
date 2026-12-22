//! OneDrive through Microsoft Graph (`/me/drive`), with the delegated `Files.ReadWrite`
//! permission: the person's own files. Items are driveItem ids; the root is `root`.
//!
//! - Downloads read the item's pre-authenticated `@microsoft.graph.downloadUrl` and fetch it
//!   through the egress guard, without the token.
//! - Uploads are single requests (250 MB at most, Graph's limit for them); a name already used
//!   gets a new name (`@microsoft.graph.conflictBehavior=rename`).
//! - Deleting moves to the OneDrive recycle bin.

use bragnan_net::reqwest::{self, Method, header};
use bragnan_storage::Staged;
use serde_json::{Value, json};
use time::OffsetDateTime;
use zeroize::Zeroizing;

use crate::http::{self, Http};
use crate::{BoxFuture, Download, DriveError, Entry, Listing, MAX_ENTRIES, MAX_MATCHES, Remote};

/// Graph's limit for a single upload request.
pub const MAX_SIMPLE_UPLOAD: u64 = 250 * 1024 * 1024;
const SELECT: &str = "id,name,size,file,folder,lastModifiedDateTime";
const PAGES: usize = 10;

pub struct OneDrive {
    http: Http,
    token: Zeroizing<String>,
}

fn entry(v: &Value) -> Option<Entry> {
    let id = v["id"].as_str()?.to_owned();
    if id.is_empty() || !crate::valid_item(crate::Kind::Onedrive, &id) {
        return None;
    }
    let folder = v["folder"].is_object();
    Some(Entry {
        id,
        name: v["name"].as_str()?.chars().take(255).collect(),
        folder,
        size: if folder { None } else { v["size"].as_i64() },
        mime: v["file"]["mimeType"]
            .as_str()
            .map(|m| m.chars().take(120).collect()),
        modified: v["lastModifiedDateTime"]
            .as_str()
            .and_then(|t| OffsetDateTime::parse(t, &time::format_description::well_known::Rfc3339).ok()),
    })
}

/// An OData string literal: single quotes doubled.
pub(crate) fn odata(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

fn item_path(item: &str) -> String {
    if item.is_empty() {
        "/me/drive/root".into()
    } else {
        format!("/me/drive/items/{item}")
    }
}

impl OneDrive {
    pub async fn connect(api: &str, token: Zeroizing<String>) -> Result<Self, DriveError> {
        Ok(OneDrive {
            http: Http::new(api, http::api_policy(api)).await?,
            token,
        })
    }

    fn request(&self, method: Method, url: &str) -> reqwest::RequestBuilder {
        self.http
            .client
            .request(method, url)
            .bearer_auth(self.token.as_str())
    }

    async fn send(&self, req: reqwest::RequestBuilder) -> Result<reqwest::Response, DriveError> {
        let res = self.http.send(req).await?;
        let s = res.status().as_u16();
        match s {
            200..=299 => Ok(res),
            401 => Err(DriveError::NeedsSignIn),
            403 => Err(DriveError::Refused("403".into())),
            409 => Err(DriveError::Exists),
            _ => Err(http::status_error(s)),
        }
    }

    /// Follows `@odata.nextLink` (kept on the API's host) for at most [`PAGES`] pages.
    async fn collection(&self, first: String) -> Result<(Vec<Entry>, bool), DriveError> {
        let mut out = Vec::new();
        let mut next = Some(first);
        for _ in 0..PAGES {
            let Some(url) = next.take() else {
                return Ok((out, false));
            };
            if !self.http.same_origin(&url) {
                return Err(DriveError::Invalid);
            }
            let v = http::json(self.send(self.request(Method::GET, &url)).await?).await?;
            out.extend(v["value"].as_array().into_iter().flatten().filter_map(entry));
            next = v["@odata.nextLink"].as_str().map(str::to_owned);
        }
        Ok((out, next.is_some()))
    }
}

impl Remote for OneDrive {
    fn list<'a>(&'a self, folder: &'a str) -> BoxFuture<'a, Result<Listing, DriveError>> {
        Box::pin(async move {
            let url = format!(
                "{}?$select={SELECT}&$top=200",
                self.http.url(&format!("{}/children", item_path(folder)))
            );
            let (entries, truncated) = self.collection(url).await?;
            Ok(Listing::finish(entries, truncated, MAX_ENTRIES))
        })
    }

    fn search<'a>(&'a self, query: &'a str) -> BoxFuture<'a, Result<Listing, DriveError>> {
        Box::pin(async move {
            let url = format!(
                "{}?$select={SELECT}&$top=100",
                self.http.url(&format!(
                    "/me/drive/root/search(q={})",
                    http::segment(&odata(query))
                ))
            );
            let (entries, truncated) = self.collection(url).await?;
            // Graph searches contents too: keep the names that match.
            let found = entries
                .into_iter()
                .filter(|e| crate::matches(&e.name, query))
                .collect();
            Ok(Listing::finish(found, truncated, MAX_MATCHES))
        })
    }

    fn download<'a>(&'a self, item: &'a str) -> BoxFuture<'a, Result<Download, DriveError>> {
        Box::pin(async move {
            if item.is_empty() {
                return Err(DriveError::Unsupported("folder"));
            }
            let v = http::json(
                self.send(self.request(Method::GET, &self.http.url(&item_path(item))))
                    .await?,
            )
            .await?;
            let entry = entry(&v).ok_or(DriveError::Invalid)?;
            if entry.folder {
                return Err(DriveError::Unsupported("folder"));
            }
            let url = v["@microsoft.graph.downloadUrl"]
                .as_str()
                .ok_or(DriveError::Unsupported("download"))?;
            let res = http::get_elsewhere(url, self.http.policy).await?;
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
            let parent = if folder.is_empty() { "root" } else { folder };
            let url = format!(
                "{}?@microsoft.graph.conflictBehavior=rename",
                self.http.url(&format!(
                    "/me/drive/items/{parent}:/{}:/content",
                    http::segment(name)
                ))
            );
            let req = self
                .request(Method::PUT, &url)
                .header(header::CONTENT_TYPE, "application/octet-stream")
                .header(header::CONTENT_LENGTH, staged.size)
                .body(http::file_body(staged).await?);
            entry(&http::json(self.send(req).await?).await?).ok_or(DriveError::Invalid)
        })
    }

    fn name<'a>(&'a self, item: &'a str) -> BoxFuture<'a, Result<String, DriveError>> {
        Box::pin(async move {
            let req = self.request(Method::GET, &self.http.url(&item_path(item)));
            let v = http::json(self.send(req).await?).await?;
            Ok(entry(&v).ok_or(DriveError::Invalid)?.name)
        })
    }

    fn rename<'a>(&'a self, item: &'a str, name: &'a str) -> BoxFuture<'a, Result<Entry, DriveError>> {
        Box::pin(async move {
            if item.is_empty() {
                return Err(DriveError::Unsupported("root"));
            }
            let req = self
                .request(Method::PATCH, &self.http.url(&item_path(item)))
                .json(&json!({ "name": name }));
            entry(&http::json(self.send(req).await?).await?).ok_or(DriveError::Invalid)
        })
    }

    fn delete<'a>(&'a self, item: &'a str) -> BoxFuture<'a, Result<(), DriveError>> {
        Box::pin(async move {
            if item.is_empty() {
                return Err(DriveError::Unsupported("root"));
            }
            self.send(self.request(Method::DELETE, &self.http.url(&item_path(item))))
                .await
                .map(drop)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn odata_literals_double_quotes() {
        assert_eq!(odata("Ada's plan"), "'Ada''s plan'");
    }

    #[test]
    fn items_are_read_from_graph() {
        let e = entry(&json!({"id": "01AB!12", "name": "Plan.docx", "size": 42,
            "file": {"mimeType": "application/pdf"}, "lastModifiedDateTime": "2026-12-01T10:00:00Z"}));
        let e = e.unwrap_or_else(|| unreachable!());
        assert_eq!((e.folder, e.size), (false, Some(42)));
        let f = entry(&json!({"id": "01CD", "name": "Docs", "folder": {"childCount": 2}}));
        assert!(f.is_some_and(|f| f.folder && f.size.is_none()));
        assert!(entry(&json!({"id": "a/b", "name": "x"})).is_none());
    }
}

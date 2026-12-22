//! Google Drive (API v3). Items are file ids; the root is `root`.
//!
//! - With the default `drive.file` scope, Bragnan sees the files it created or was given, never
//!   the rest of the drive; with `drive` (chosen by the administrator) the whole drive.
//! - Google Docs, Sheets, Slides and Drawings have no bytes of their own: they are exported to
//!   Word, Excel, PowerPoint and PNG (10 MB at most, Google's limit).
//! - Uploads use a resumable session (any size), whose address must stay on Google's host.
//! - Deleting moves to Google's trash.

use bragnan_net::reqwest::{self, Method, header};
use bragnan_storage::Staged;
use serde_json::{Value, json};
use time::OffsetDateTime;
use zeroize::Zeroizing;

use crate::http::{self, Http};
use crate::{BoxFuture, Download, DriveError, Entry, Listing, MAX_ENTRIES, MAX_MATCHES, Remote};

pub const FOLDER: &str = "application/vnd.google-apps.folder";
const FIELDS: &str = "id,name,mimeType,size,modifiedTime";
const PAGES: usize = 5;

/// What a Google document is exported to, with the extension added to its name.
pub fn export_format(mime: &str) -> Option<(&'static str, &'static str)> {
    Some(match mime {
        "application/vnd.google-apps.document" => (
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            "docx",
        ),
        "application/vnd.google-apps.spreadsheet" => (
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            "xlsx",
        ),
        "application/vnd.google-apps.presentation" => (
            "application/vnd.openxmlformats-officedocument.presentationml.presentation",
            "pptx",
        ),
        "application/vnd.google-apps.drawing" => ("image/png", "png"),
        _ => return None,
    })
}

pub struct GoogleDrive {
    http: Http,
    token: Zeroizing<String>,
}

/// A query string literal: backslashes and quotes escaped.
pub(crate) fn literal(s: &str) -> String {
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
}

fn entry(v: &Value) -> Option<Entry> {
    let id = v["id"].as_str()?.to_owned();
    if !crate::valid_item(crate::Kind::GoogleDrive, &id) || id.is_empty() {
        return None;
    }
    let mime = v["mimeType"].as_str().unwrap_or_default();
    let folder = mime == FOLDER;
    Some(Entry {
        id,
        name: v["name"].as_str()?.chars().take(255).collect(),
        folder,
        size: v["size"].as_str().and_then(|s| s.parse().ok()),
        mime: (!folder && !mime.is_empty()).then(|| mime.chars().take(120).collect()),
        modified: v["modifiedTime"]
            .as_str()
            .and_then(|t| OffsetDateTime::parse(t, &time::format_description::well_known::Rfc3339).ok()),
    })
}

impl GoogleDrive {
    pub async fn connect(api: &str, token: Zeroizing<String>) -> Result<Self, DriveError> {
        Ok(GoogleDrive {
            http: Http::new(api, http::api_policy(api)).await?,
            token,
        })
    }

    /// An API address with its query.
    fn api(&self, path: &str, params: &[(&str, &str)]) -> String {
        let mut url = self.http.url(path);
        if !params.is_empty() {
            url.push('?');
            url.push_str(
                &url::form_urlencoded::Serializer::new(String::new())
                    .extend_pairs(params)
                    .finish(),
            );
        }
        url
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
            _ => Err(http::status_error(s)),
        }
    }

    async fn files(&self, q: &str) -> Result<(Vec<Entry>, bool), DriveError> {
        let mut out = Vec::new();
        let mut token: Option<String> = None;
        for _ in 0..PAGES {
            let fields = format!("nextPageToken,files({FIELDS})");
            let mut params = vec![
                ("q", q),
                ("fields", fields.as_str()),
                ("pageSize", "1000"),
                ("orderBy", "folder,name"),
            ];
            if let Some(t) = &token {
                params.push(("pageToken", t));
            }
            let req = self.request(Method::GET, &self.api("/drive/v3/files", &params));
            let v = http::json(self.send(req).await?).await?;
            out.extend(v["files"].as_array().into_iter().flatten().filter_map(entry));
            match v["nextPageToken"].as_str() {
                Some(t) if !t.is_empty() => token = Some(t.to_owned()),
                _ => return Ok((out, false)),
            }
        }
        Ok((out, true))
    }

    async fn metadata(&self, id: &str) -> Result<Entry, DriveError> {
        let req = self.request(
            Method::GET,
            &self.api(&format!("/drive/v3/files/{id}"), &[("fields", FIELDS)]),
        );
        entry(&http::json(self.send(req).await?).await?).ok_or(DriveError::Invalid)
    }

    async fn patch(&self, id: &str, body: Value) -> Result<Entry, DriveError> {
        let req = self
            .request(
                Method::PATCH,
                &self.api(&format!("/drive/v3/files/{id}"), &[("fields", FIELDS)]),
            )
            .json(&body);
        entry(&http::json(self.send(req).await?).await?).ok_or(DriveError::Invalid)
    }
}

fn folder_id(folder: &str) -> &str {
    if folder.is_empty() { "root" } else { folder }
}

impl Remote for GoogleDrive {
    fn list<'a>(&'a self, folder: &'a str) -> BoxFuture<'a, Result<Listing, DriveError>> {
        Box::pin(async move {
            let q = format!("{} in parents and trashed = false", literal(folder_id(folder)));
            let (entries, truncated) = self.files(&q).await?;
            Ok(Listing::finish(entries, truncated, MAX_ENTRIES))
        })
    }

    fn search<'a>(&'a self, query: &'a str) -> BoxFuture<'a, Result<Listing, DriveError>> {
        Box::pin(async move {
            let q = format!("name contains {} and trashed = false", literal(query));
            let (entries, truncated) = self.files(&q).await?;
            Ok(Listing::finish(entries, truncated, MAX_MATCHES))
        })
    }

    fn download<'a>(&'a self, item: &'a str) -> BoxFuture<'a, Result<Download, DriveError>> {
        Box::pin(async move {
            let mut entry = self.metadata(folder_id(item)).await?;
            if entry.folder {
                return Err(DriveError::Unsupported("folder"));
            }
            let mime = entry.mime.clone().unwrap_or_default();
            let res = if let Some((to, ext)) = export_format(&mime) {
                entry.name = format!("{}.{ext}", entry.name);
                entry.mime = Some(to.to_owned());
                entry.size = None;
                let req = self.request(
                    Method::GET,
                    &self.api(&format!("/drive/v3/files/{item}/export"), &[("mimeType", to)]),
                );
                self.send(req).await?
            } else if mime.starts_with("application/vnd.google-apps.") {
                // Forms, sites, shortcuts… have no file to download.
                return Err(DriveError::Unsupported("google_document"));
            } else {
                let req = self.request(
                    Method::GET,
                    &self.api(&format!("/drive/v3/files/{item}"), &[("alt", "media")]),
                );
                self.send(req).await?
            };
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
            let start = self
                .request(
                    Method::POST,
                    &self.api(
                        "/upload/drive/v3/files",
                        &[("uploadType", "resumable"), ("fields", FIELDS)],
                    ),
                )
                .header("x-upload-content-length", staged.size)
                .json(&json!({ "name": name, "parents": [folder_id(folder)] }));
            let res = self.send(start).await?;
            let session = res
                .headers()
                .get(header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned)
                .ok_or(DriveError::Invalid)?;
            // The session address comes from the answer: it must stay on the API's own host.
            if !self.http.same_origin(&session) {
                return Err(DriveError::Invalid);
            }
            let put = self
                .request(Method::PUT, &session)
                .header(header::CONTENT_LENGTH, staged.size)
                .body(http::file_body(staged).await?);
            entry(&http::json(self.send(put).await?).await?).ok_or(DriveError::Invalid)
        })
    }

    fn name<'a>(&'a self, item: &'a str) -> BoxFuture<'a, Result<String, DriveError>> {
        Box::pin(async move { Ok(self.metadata(item).await?.name) })
    }

    fn rename<'a>(&'a self, item: &'a str, name: &'a str) -> BoxFuture<'a, Result<Entry, DriveError>> {
        Box::pin(async move {
            if item.is_empty() {
                return Err(DriveError::Unsupported("root"));
            }
            self.patch(item, json!({ "name": name })).await
        })
    }

    fn delete<'a>(&'a self, item: &'a str) -> BoxFuture<'a, Result<(), DriveError>> {
        Box::pin(async move {
            if item.is_empty() {
                return Err(DriveError::Unsupported("root"));
            }
            self.patch(item, json!({ "trashed": true })).await.map(drop)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_literals_are_escaped() {
        assert_eq!(literal(r"quinn's paper\essay"), r"'quinn\'s paper\\essay'");
    }

    #[test]
    fn google_documents_are_exported_to_office_formats() {
        assert_eq!(
            export_format("application/vnd.google-apps.spreadsheet").map(|f| f.1),
            Some("xlsx")
        );
        assert_eq!(export_format("application/pdf"), None);
    }
}

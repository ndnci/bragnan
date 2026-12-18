//! WebDAV (RFC 4918): Nextcloud and ownCloud (`https://cloud.example.org/remote.php/dav/files/<user>/`),
//! and any WebDAV server. The configured URL is the drive's root; items are paths below it.
//!
//! - Listing is `PROPFIND` with `Depth: 1`; the multistatus answer is parsed without DTDs.
//! - Uploads use `If-None-Match: *` and renames `Overwrite: F`, so nothing is replaced silently.
//! - Searching walks the folders breadth first, a bounded number of them (WebDAV has no common
//!   search).

use std::collections::VecDeque;

use base64::Engine;
use bragnan_net::reqwest::{self, Method, header};
use bragnan_storage::Staged;
use time::OffsetDateTime;
use zeroize::Zeroizing;

use crate::http::{self, Http};
use crate::{
    BoxFuture, Download, DriveError, Entry, Listing, MAX_ENTRIES, MAX_MATCHES, Remote, base_name, join,
    matches, parent_of,
};

/// Folders a search reads at most.
const SEARCH_FOLDERS: usize = 40;

const PROPFIND: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:"><d:prop><d:resourcetype/><d:getcontentlength/><d:getcontenttype/><d:getlastmodified/></d:prop></d:propfind>"#;

pub struct WebDav {
    http: Http,
    /// The root's path, decoded, ending with `/`.
    root_path: String,
    authorization: Zeroizing<String>,
}

/// Normalises a root URL: `http(s)`, no query or fragment, ending with `/`.
pub fn normalise_url(raw: &str) -> Option<String> {
    let mut url = bragnan_net::validate_url(raw).ok()?;
    if url.query().is_some() {
        return None;
    }
    url.set_query(None);
    let mut s: String = url.into();
    if !s.ends_with('/') {
        s.push('/');
    }
    Some(s)
}

impl WebDav {
    pub async fn connect(
        url: &str,
        username: &str,
        password: &str,
        allow_private: bool,
    ) -> Result<Self, DriveError> {
        let url = normalise_url(url).ok_or(DriveError::NotAllowed)?;
        let http = Http::new(&url, http::user_policy(allow_private)).await?;
        let root_path = decode(http.base.path());
        let authorization = Zeroizing::new(format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode(format!("{username}:{password}"))
        ));
        Ok(WebDav {
            http,
            root_path,
            authorization,
        })
    }

    fn url(&self, item: &str, folder: bool) -> String {
        let mut u = format!("{}{}", self.http.base.as_str(), http::path(item));
        if folder && !item.is_empty() {
            u.push('/');
        }
        u
    }

    fn request(&self, method: Method, url: &str) -> reqwest::RequestBuilder {
        self.http
            .client
            .request(method, url)
            .header(header::AUTHORIZATION, self.authorization.as_str())
    }

    async fn send(&self, req: reqwest::RequestBuilder) -> Result<reqwest::Response, DriveError> {
        let res = self.http.send(req).await?;
        let s = res.status().as_u16();
        match s {
            200..=299 => Ok(res),
            401 | 403 => Err(DriveError::Refused(s.to_string())),
            412 => Err(DriveError::Exists),
            _ => Err(http::status_error(s)),
        }
    }

    async fn propfind(&self, folder: &str) -> Result<Vec<Entry>, DriveError> {
        let req = self
            .request(
                Method::from_bytes(b"PROPFIND").map_err(|_| DriveError::Invalid)?,
                &self.url(folder, true),
            )
            .header("depth", "1")
            .header(header::CONTENT_TYPE, "application/xml; charset=utf-8")
            .body(PROPFIND);
        let res = self.send(req).await?;
        let body = http::text(res).await?;
        let mut entries = parse_multistatus(&body, &self.root_path)?;
        entries.retain(|e| e.id != folder && !e.id.is_empty());
        Ok(entries)
    }
}

fn decode(s: &str) -> String {
    percent_encoding::percent_decode_str(s)
        .decode_utf8_lossy()
        .into_owned()
}

/// Parses a `207 Multi-Status` answer into entries whose ids are paths below `root_path`.
/// Answers outside the root are left out.
pub(crate) fn parse_multistatus(xml: &str, root_path: &str) -> Result<Vec<Entry>, DriveError> {
    let doc = roxmltree::Document::parse_with_options(
        xml,
        roxmltree::ParsingOptions {
            allow_dtd: false,
            nodes_limit: 500_000,
            ..roxmltree::ParsingOptions::default()
        },
    )
    .map_err(|_| DriveError::Invalid)?;
    let dav = |n: &roxmltree::Node, name: &str| n.is_element() && n.tag_name().name() == name;
    let mut out = Vec::new();
    for resp in doc.descendants().filter(|n| dav(n, "response")) {
        let Some(href) = resp.children().find(|n| dav(n, "href")).and_then(|n| n.text()) else {
            continue;
        };
        // An absolute URL or an absolute path.
        let path = match bragnan_net::Url::parse(href.trim()) {
            Ok(u) => u.path().to_owned(),
            Err(_) => href.trim().to_owned(),
        };
        let path = decode(&path);
        let Some(rel) = path.strip_prefix(root_path).or_else(|| {
            // The root itself, written without its final slash.
            (path.trim_end_matches('/') == root_path.trim_end_matches('/')).then_some("")
        }) else {
            continue;
        };
        let id = rel.trim_matches('/').to_owned();
        if !crate::valid_item(crate::Kind::Webdav, &id) {
            continue;
        }
        // Properties found (200) only.
        let props: Vec<roxmltree::Node> = resp
            .children()
            .filter(|n| dav(n, "propstat"))
            .filter(|ps| {
                ps.children()
                    .find(|n| dav(n, "status"))
                    .and_then(|n| n.text())
                    .is_none_or(|t| t.contains(" 200"))
            })
            .flat_map(|ps| ps.children().filter(|n| dav(n, "prop")))
            .collect();
        let prop = |name: &str| props.iter().flat_map(|p| p.children()).find(|n| dav(n, name));
        let folder = prop("resourcetype").is_some_and(|rt| rt.children().any(|n| dav(&n, "collection")));
        let size = prop("getcontentlength")
            .and_then(|n| n.text())
            .and_then(|t| t.trim().parse().ok());
        let mime = prop("getcontenttype")
            .and_then(|n| n.text())
            .map(|t| t.trim().chars().take(120).collect::<String>())
            .filter(|t| !t.is_empty());
        let modified = prop("getlastmodified")
            .and_then(|n| n.text())
            .and_then(|t| httpdate::parse_http_date(t.trim()).ok())
            .map(OffsetDateTime::from);
        out.push(Entry {
            name: base_name(&id).to_owned(),
            id,
            folder,
            size: if folder { None } else { size },
            mime: if folder { None } else { mime },
            modified,
        });
    }
    Ok(out)
}

impl Remote for WebDav {
    fn list<'a>(&'a self, folder: &'a str) -> BoxFuture<'a, Result<Listing, DriveError>> {
        Box::pin(async move {
            let entries = self.propfind(folder).await?;
            Ok(Listing::finish(entries, false, MAX_ENTRIES))
        })
    }

    fn search<'a>(&'a self, query: &'a str) -> BoxFuture<'a, Result<Listing, DriveError>> {
        Box::pin(async move {
            let mut queue = VecDeque::from([String::new()]);
            let mut found = Vec::new();
            let mut read = 0;
            let mut truncated = false;
            while let Some(folder) = queue.pop_front() {
                if read == SEARCH_FOLDERS || found.len() >= MAX_MATCHES {
                    truncated = true;
                    break;
                }
                read += 1;
                for e in self.propfind(&folder).await? {
                    if e.folder {
                        queue.push_back(e.id.clone());
                    }
                    if matches(&e.name, query) {
                        found.push(e);
                    }
                }
            }
            Ok(Listing::finish(found, truncated, MAX_MATCHES))
        })
    }

    fn download<'a>(&'a self, item: &'a str) -> BoxFuture<'a, Result<Download, DriveError>> {
        Box::pin(async move {
            if item.is_empty() {
                return Err(DriveError::Unsupported("folder"));
            }
            let res = self
                .send(self.request(Method::GET, &self.url(item, false)))
                .await?;
            let mime = res
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .map(|v| v.chars().take(120).collect());
            let entry = Entry {
                id: item.to_owned(),
                name: base_name(item).to_owned(),
                folder: false,
                size: http::content_length(&res),
                mime,
                modified: None,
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
            let id = join(folder, name);
            let req = self
                .request(Method::PUT, &self.url(&id, false))
                .header(header::IF_NONE_MATCH, "*")
                .header(header::CONTENT_LENGTH, staged.size)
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
            if item.is_empty() {
                return Err(DriveError::Unsupported("root"));
            }
            let target = join(parent_of(item), name);
            // Folders are listed to know what they are; a missing item answers 404 here.
            let folder = self
                .propfind(parent_of(item))
                .await?
                .into_iter()
                .find(|e| e.id == item)
                .ok_or(DriveError::NotFound)?
                .folder;
            let req = self
                .request(
                    Method::from_bytes(b"MOVE").map_err(|_| DriveError::Invalid)?,
                    &self.url(item, folder),
                )
                .header("destination", self.url(&target, folder))
                .header("overwrite", "F");
            self.send(req).await?;
            Ok(Entry {
                name: name.to_owned(),
                id: target,
                folder,
                size: None,
                mime: None,
                modified: None,
            })
        })
    }

    fn delete<'a>(&'a self, item: &'a str) -> BoxFuture<'a, Result<(), DriveError>> {
        Box::pin(async move {
            if item.is_empty() {
                return Err(DriveError::Unsupported("root"));
            }
            self.send(self.request(Method::DELETE, &self.url(item, false)))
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
    fn multistatus_answers_become_entries() {
        let xml = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:oc="http://owncloud.org/ns">
 <d:response><d:href>/remote.php/dav/files/ada/Docs/</d:href>
  <d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>
 <d:response><d:href>/remote.php/dav/files/ada/Docs/Rapport%20%C3%A9t%C3%A9.pdf</d:href>
  <d:propstat><d:prop><d:resourcetype/><d:getcontentlength>1234</d:getcontentlength>
   <d:getcontenttype>application/pdf</d:getcontenttype>
   <d:getlastmodified>Wed, 02 Dec 2026 10:00:00 GMT</d:getlastmodified></d:prop>
   <d:status>HTTP/1.1 200 OK</d:status></d:propstat>
  <d:propstat><d:prop><oc:size/></d:prop><d:status>HTTP/1.1 404 Not Found</d:status></d:propstat></d:response>
 <D:response xmlns:D="DAV:"><D:href>https://cloud.example.org/remote.php/dav/files/ada/Docs/Photos/</D:href>
  <D:propstat><D:prop><D:resourcetype><D:collection/></D:resourcetype></D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>
 <d:response><d:href>/elsewhere/secret.txt</d:href></d:response>
 <d:response><d:href>/remote.php/dav/files/ada/Docs/..%2F..%2Fx</d:href></d:response>
</d:multistatus>"#;
        let e = parse_multistatus(xml, "/remote.php/dav/files/ada/").unwrap();
        assert_eq!(e.len(), 3, "{e:?}");
        assert_eq!((e[0].id.as_str(), e[0].folder), ("Docs", true));
        assert_eq!(e[1].id, "Docs/Rapport été.pdf");
        assert_eq!(e[1].name, "Rapport été.pdf");
        assert_eq!(e[1].size, Some(1234));
        assert_eq!(e[1].mime.as_deref(), Some("application/pdf"));
        assert!(e[1].modified.is_some());
        assert_eq!((e[2].id.as_str(), e[2].folder), ("Docs/Photos", true));
    }

    #[test]
    fn documents_with_a_dtd_are_refused() {
        let xml = r#"<?xml version="1.0"?><!DOCTYPE x [<!ENTITY a "aaaa">]><d:multistatus xmlns:d="DAV:">&a;</d:multistatus>"#;
        assert_eq!(parse_multistatus(xml, "/"), Err(DriveError::Invalid));
    }

    #[test]
    fn root_urls_are_normalised() {
        assert_eq!(
            normalise_url("https://cloud.example.org/remote.php/dav/files/ada").as_deref(),
            Some("https://cloud.example.org/remote.php/dav/files/ada/")
        );
        assert_eq!(normalise_url("https://u:p@cloud.example.org/"), None);
        assert_eq!(normalise_url("ftp://cloud.example.org/"), None);
        assert_eq!(normalise_url("https://cloud.example.org/?a=b"), None);
    }
}

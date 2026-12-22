//! Personal drives (S-006, ADR-0072): Google Drive, OneDrive, Dropbox, WebDAV (Nextcloud,
//! ownCloud, any WebDAV server) and a person's own S3-compatible bucket.
//!
//! - Bragnan's own files stay the main storage. A drive is read or changed on demand: browsed,
//!   searched by name, downloaded, uploaded to, renamed, deleted, and copied into Bragnan's files
//!   (scanned and counted against the quota like any upload) or back.
//! - A drive belongs to one person: invisible to everyone else and to their agents (row-level
//!   security). An instance administrator may share one of their own drives with workspaces they
//!   belong to, for reading or also for writing ([`store`]).
//! - Passwords and keys are sealed with the envelope encryption; Google, Microsoft and Dropbox
//!   use the person's OAuth connection (`bragnan-oauth`), whose tokens never leave it except as
//!   the bearer of one request. Every request goes through the egress guard.
//! - What a drive returns (names, contents) is outside content: the agent reads it as data.

pub mod dropbox;
pub mod google;
mod http;
pub mod onedrive;
pub mod s3;
pub mod service;
pub mod store;
#[cfg(feature = "testing")]
pub mod testing;
pub mod webdav;

use std::pin::Pin;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_storage::{ByteStream, Staged};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

pub use service::Service;

pub type BoxFuture<'a, T> = Pin<Box<dyn std::future::Future<Output = T> + Send + 'a>>;

/// AAD purpose of a drive's sealed password or keys (also listed for key rotation).
pub const CREDENTIALS_PURPOSE: &str = "drive.credentials";
/// Entries one listing or search returns at most.
pub const MAX_ENTRIES: usize = 2000;
/// Matches one search returns at most.
pub const MAX_MATCHES: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = DriveKind)]
pub enum Kind {
    GoogleDrive,
    Onedrive,
    Dropbox,
    Webdav,
    S3,
}

impl Kind {
    pub const ALL: [Kind; 5] = [
        Kind::GoogleDrive,
        Kind::Onedrive,
        Kind::Dropbox,
        Kind::Webdav,
        Kind::S3,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Kind::GoogleDrive => "google_drive",
            Kind::Onedrive => "onedrive",
            Kind::Dropbox => "dropbox",
            Kind::Webdav => "webdav",
            Kind::S3 => "s3",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }

    /// The OAuth provider a kind signs in with, when it does.
    pub fn provider(self) -> Option<bragnan_oauth::Provider> {
        match self {
            Kind::GoogleDrive => Some(bragnan_oauth::Provider::Google),
            Kind::Onedrive => Some(bragnan_oauth::Provider::Microsoft),
            Kind::Dropbox => Some(bragnan_oauth::Provider::Dropbox),
            Kind::Webdav | Kind::S3 => None,
        }
    }

    /// Whether item ids are paths from the root (`Documents/report.pdf`) rather than the
    /// service's own ids.
    pub fn uses_paths(self) -> bool {
        matches!(self, Kind::Dropbox | Kind::Webdav | Kind::S3)
    }
}

/// A file or folder in a drive.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = DriveEntry)]
pub struct Entry {
    /// The item's id in this drive: a path from the root for WebDAV, S3 and Dropbox, the
    /// service's id for Google Drive and OneDrive. Opaque: give it back as it is.
    pub id: String,
    pub name: String,
    pub folder: bool,
    pub size: Option<i64>,
    /// The type the service reports (files only).
    pub mime: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub modified: Option<OffsetDateTime>,
}

/// A folder's entries, or a search's matches.
#[derive(Debug, Clone, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = DriveListing)]
pub struct Listing {
    pub entries: Vec<Entry>,
    /// More entries exist than were listed (see [`MAX_ENTRIES`], [`MAX_MATCHES`]).
    pub truncated: bool,
}

impl Listing {
    /// Folders first, then by name; never more than `max`.
    pub(crate) fn finish(mut entries: Vec<Entry>, mut truncated: bool, max: usize) -> Self {
        entries.sort_by(|a, b| {
            b.folder
                .cmp(&a.folder)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        if entries.len() > max {
            entries.truncate(max);
            truncated = true;
        }
        Listing { entries, truncated }
    }
}

/// A downloaded file: what it is, and its bytes.
pub struct Download {
    pub entry: Entry,
    pub body: ByteStream,
}

/// Why a drive could not do what was asked. Never carries a secret.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DriveError {
    #[error("not found")]
    NotFound,
    /// Something with that name is already there.
    #[error("already exists")]
    Exists,
    /// The service refused (wrong password, no permission…): its code, kept short.
    #[error("refused: {0}")]
    Refused(String),
    /// Network trouble, timeouts, 5xx: worth trying again later.
    #[error("unavailable: {0}")]
    Unavailable(String),
    /// The service no longer accepts the sign-in.
    #[error("needs a new sign-in")]
    NeedsSignIn,
    #[error("too large")]
    TooLarge,
    /// This drive cannot do that (a code: `folder`, `google_form`…).
    #[error("not supported: {0}")]
    Unsupported(&'static str),
    /// The address is not allowed by the egress guard.
    #[error("address not allowed")]
    NotAllowed,
    /// The answer could not be understood.
    #[error("invalid answer")]
    Invalid,
}

impl DriveError {
    /// A stable code for the API and the drive's status.
    pub fn code(&self) -> &'static str {
        match self {
            DriveError::NotFound => "not_found",
            DriveError::Exists => "taken",
            DriveError::Refused(_) => "refused",
            DriveError::Unavailable(_) => "unreachable",
            DriveError::NeedsSignIn => "needs_sign_in",
            DriveError::TooLarge => "too_large",
            DriveError::Unsupported(_) => "unsupported",
            DriveError::NotAllowed => "not_allowed",
            DriveError::Invalid => "invalid_response",
        }
    }

    /// A short, secret-free explanation for the owner.
    pub fn detail(&self) -> String {
        self.to_string().chars().take(200).collect()
    }
}

impl From<DriveError> for Error {
    fn from(e: DriveError) -> Self {
        match &e {
            DriveError::NotFound => Error::new(ErrorKind::NotFound, "This item is not in the drive."),
            DriveError::Exists => Error::field("name", "taken"),
            DriveError::TooLarge => Error::new(
                ErrorKind::PayloadTooLarge,
                "The file is too large for this drive.",
            ),
            DriveError::Unsupported(what) => {
                let mut err = Error::new(ErrorKind::BadRequest, "This drive cannot do that.");
                err.fields.push(bragnan_core::error::FieldError {
                    field: "item".into(),
                    code: format!("unsupported_{what}"),
                });
                err
            }
            DriveError::NeedsSignIn => Error::new(
                ErrorKind::Conflict,
                "This drive needs a new sign-in (My Bragnan → Drives).",
            ),
            DriveError::Refused(_) => Error::new(
                ErrorKind::Conflict,
                "The drive refused: check its address and password in My Bragnan → Drives.",
            ),
            DriveError::NotAllowed => Error::field("url", "not_allowed"),
            DriveError::Unavailable(_) | DriveError::Invalid => Error::new(
                ErrorKind::Unavailable,
                "The drive could not be reached. Try again later.",
            ),
        }
        .with_source(e)
    }
}

impl From<bragnan_storage::StoreError> for DriveError {
    fn from(e: bragnan_storage::StoreError) -> Self {
        use bragnan_storage::StoreError as S;
        match e {
            S::TooLarge => DriveError::TooLarge,
            S::NotFound => DriveError::NotFound,
            other => DriveError::Unavailable(other.to_string()),
        }
    }
}

/// One drive's files, whatever the service.
pub trait Remote: Send + Sync {
    /// A folder's entries (`""`: the root).
    fn list<'a>(&'a self, folder: &'a str) -> BoxFuture<'a, Result<Listing, DriveError>>;

    /// Files and folders whose name contains `query` (case-insensitive), anywhere in the drive.
    fn search<'a>(&'a self, query: &'a str) -> BoxFuture<'a, Result<Listing, DriveError>>;

    /// A file's bytes, and what it is.
    fn download<'a>(&'a self, item: &'a str) -> BoxFuture<'a, Result<Download, DriveError>>;

    /// Puts a staged file named `name` in `folder`. Services that keep both files rename the new
    /// one; the others refuse with [`DriveError::Exists`].
    fn upload<'a>(
        &'a self,
        folder: &'a str,
        name: &'a str,
        staged: &'a Staged,
    ) -> BoxFuture<'a, Result<Entry, DriveError>>;

    fn rename<'a>(&'a self, item: &'a str, name: &'a str) -> BoxFuture<'a, Result<Entry, DriveError>>;

    /// The name of an item, where its id is not its path already.
    fn name<'a>(&'a self, item: &'a str) -> BoxFuture<'a, Result<String, DriveError>> {
        Box::pin(async move { Ok(item.to_owned()) })
    }

    /// Deletes an item (into the service's trash when it has one).
    fn delete<'a>(&'a self, item: &'a str) -> BoxFuture<'a, Result<(), DriveError>>;
}

/// Checks an item id from a request: at most 2 KB, no control characters; for drives whose ids
/// are paths, `/`-separated names without `.` or `..` and no leading or trailing `/`.
pub fn valid_item(kind: Kind, item: &str) -> bool {
    if item.len() > 2048 || item.chars().any(char::is_control) {
        return false;
    }
    if kind.uses_paths() {
        item.is_empty()
            || item
                .split('/')
                .all(|seg| !seg.is_empty() && seg != "." && seg != ".." && !seg.contains('\\'))
    } else {
        item.is_empty()
            || item
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'!' | b'.'))
    }
}

/// Joins a folder path and a name.
pub(crate) fn join(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.to_owned()
    } else {
        format!("{folder}/{name}")
    }
}

/// The last segment of a path.
pub(crate) fn base_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The folder part of a path (`""` at the root).
pub(crate) fn parent_of(path: &str) -> &str {
    path.rsplit_once('/').map(|(p, _)| p).unwrap_or("")
}

/// Whether `name` contains `query`, ignoring case.
pub(crate) fn matches(name: &str, query: &str) -> bool {
    name.to_lowercase().contains(&query.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_round_trip() {
        for k in Kind::ALL {
            assert_eq!(Kind::parse(k.as_str()), Some(k));
        }
        assert_eq!(Kind::parse("ftp"), None);
    }

    #[test]
    fn item_ids_cannot_escape() {
        for ok in ["", "Documents", "Documents/report 2026.pdf", "été/ß"] {
            assert!(valid_item(Kind::Webdav, ok), "{ok}");
        }
        for bad in ["/a", "a/", "a//b", "../a", "a/../b", "./a", "a\\b", "a\nb"] {
            assert!(!valid_item(Kind::Webdav, bad), "{bad}");
            assert!(!valid_item(Kind::S3, bad), "{bad}");
        }
        assert!(valid_item(Kind::GoogleDrive, "1AbC-d_e"));
        assert!(valid_item(Kind::Onedrive, "01ABC!123"));
        for bad in ["a/b", "a b", "a'b", "a?b"] {
            assert!(!valid_item(Kind::GoogleDrive, bad), "{bad}");
        }
        assert!(!valid_item(Kind::Webdav, &"a".repeat(2049)));
    }

    #[test]
    fn paths_split_and_join() {
        assert_eq!(join("", "a.txt"), "a.txt");
        assert_eq!(join("x/y", "a.txt"), "x/y/a.txt");
        assert_eq!(base_name("x/y/a.txt"), "a.txt");
        assert_eq!(parent_of("x/y/a.txt"), "x/y");
        assert_eq!(parent_of("a.txt"), "");
        assert!(matches("Report-2026.PDF", "report"));
    }

    #[test]
    fn listings_put_folders_first_and_stop_at_the_limit() {
        let e = |name: &str, folder: bool| Entry {
            id: name.into(),
            name: name.into(),
            folder,
            size: None,
            mime: None,
            modified: None,
        };
        let l = Listing::finish(vec![e("b", false), e("z", true), e("A", false)], false, 2);
        assert_eq!(
            l.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
            ["z", "A"]
        );
        assert!(l.truncated);
    }
}

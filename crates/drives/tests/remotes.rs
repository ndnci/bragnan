//! Each kind of drive against its stand-in server: list, search, upload, download, rename and
//! delete, with names outside ASCII, and refusals (a wrong password, a token not accepted).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use bragnan_drives::testing::{self, StandIn};
use bragnan_drives::{DriveError, Remote};
use futures_util::StreamExt;
use zeroize::Zeroizing;

async fn read(remote: &dyn Remote, item: &str) -> (bragnan_drives::Entry, Vec<u8>) {
    let mut dl = remote.download(item).await.unwrap();
    let mut out = Vec::new();
    while let Some(c) = dl.body.next().await {
        out.extend_from_slice(&c.unwrap());
    }
    (dl.entry, out)
}

async fn staged(bytes: &[u8]) -> bragnan_storage::Staged {
    let dir = std::env::temp_dir().join(format!("bragnan-drives-{}", uuid::Uuid::now_v7()));
    bragnan_storage::stage::stage_bytes(&dir, bytes).await.unwrap()
}

/// The same story on every kind: the drive holds `Docs/Plan été.txt` and `notes.md`.
async fn story(remote: &dyn Remote, server: &StandIn, docs: &str) {
    let root = remote.list("").await.unwrap();
    let names: Vec<&str> = root.entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["Docs", "notes.md"], "{root:?}");
    assert!(root.entries[0].folder && !root.entries[1].folder);
    assert_eq!(root.entries[0].id, docs);

    let inside = remote.list(docs).await.unwrap();
    assert_eq!(inside.entries.len(), 1);
    let plan = inside.entries[0].clone();
    assert_eq!(plan.name, "Plan été.txt");
    assert_eq!(plan.size, Some(5));

    let (entry, bytes) = read(remote, &plan.id).await;
    assert_eq!(bytes, b"hello");
    assert_eq!(entry.name, "Plan été.txt");

    let found = remote.search("PLAN").await.unwrap();
    assert_eq!(found.entries.len(), 1, "{found:?}");
    assert_eq!(found.entries[0].name, "Plan été.txt");

    let s = staged(b"from bragnan").await;
    let up = remote.upload(docs, "Rapport ß.pdf", &s).await.unwrap();
    s.discard().await;
    assert_eq!(up.name, "Rapport ß.pdf");
    assert_eq!(read(remote, &up.id).await.1, b"from bragnan");

    let renamed = remote.rename(&up.id, "Final.pdf").await.unwrap();
    assert_eq!(renamed.name, "Final.pdf");
    assert_eq!(
        server.tree.read("Docs/Final.pdf").as_deref(),
        Some(&b"from bragnan"[..])
    );
    assert!(!server.tree.exists("Docs/Rapport ß.pdf"));

    // Whoever is asked about it reads its name, whatever the drive calls it.
    assert!(remote.name(&renamed.id).await.unwrap().ends_with("Final.pdf"));
    remote.delete(&renamed.id).await.unwrap();
    assert!(!server.tree.exists("Docs/Final.pdf"));
    assert!(matches!(
        remote.download(&renamed.id).await.err(),
        Some(DriveError::NotFound)
    ));
}

fn fill(server: &StandIn) {
    server.tree.put("Docs/Plan été.txt", b"hello");
    server.tree.put("notes.md", b"# notes");
}

#[tokio::test]
async fn webdav_drives() {
    let server = testing::webdav("ada", "s3cret pass").await;
    fill(&server);
    let remote = bragnan_drives::webdav::WebDav::connect(&server.url, "ada", "s3cret pass", true)
        .await
        .unwrap();
    story(&remote, &server, "Docs").await;
    // Nothing is replaced silently.
    let s = staged(b"x").await;
    assert_eq!(
        remote.upload("", "notes.md", &s).await.err(),
        Some(DriveError::Exists)
    );
    s.discard().await;
    assert_eq!(server.tree.read("notes.md").as_deref(), Some(&b"# notes"[..]));
    // A wrong password is refused; a public-only drive may not reach a loopback address.
    let wrong = bragnan_drives::webdav::WebDav::connect(&server.url, "ada", "nope", true)
        .await
        .unwrap();
    assert!(matches!(wrong.list("").await, Err(DriveError::Refused(_))));
    let url = server.url.replace("http://", "https://");
    assert_eq!(
        bragnan_drives::webdav::WebDav::connect(&url, "ada", "x", false)
            .await
            .err(),
        Some(DriveError::NotAllowed)
    );
}

#[tokio::test]
async fn s3_drives() {
    let server = testing::s3("AKIDEXAMPLE").await;
    fill(&server);
    let cfg = |key: &str| bragnan_drives::s3::Config {
        endpoint: server.url.clone(),
        region: "us-east-1".into(),
        bucket: testing::S3_BUCKET.into(),
        prefix: String::new(),
        path_style: true,
        access_key: key.into(),
        secret_key: Zeroizing::new("secret".into()),
    };
    let remote = bragnan_drives::s3::S3::connect(cfg("AKIDEXAMPLE"), true)
        .await
        .unwrap();
    story(&remote, &server, "Docs").await;
    // S3 has no folders to rename or delete.
    assert_eq!(
        remote.delete("Docs").await.err(),
        Some(DriveError::Unsupported("folder"))
    );
    let other = bragnan_drives::s3::S3::connect(cfg("ANOTHER-KEY"), true)
        .await
        .unwrap();
    assert!(matches!(other.list("").await, Err(DriveError::Refused(_))));
}

fn token_check() -> testing::Check {
    Arc::new(|t: &str| t == "good-token")
}

#[tokio::test]
async fn google_drives() {
    let server = testing::google(token_check()).await;
    fill(&server);
    let docs = server.tree.id("Docs").unwrap();
    let remote =
        bragnan_drives::google::GoogleDrive::connect(&server.url, Zeroizing::new("good-token".into()))
            .await
            .unwrap();
    story(&remote, &server, &docs).await;
    // Google documents are exported.
    let id = server
        .tree
        .put_typed("Budget", b"sheet", "application/vnd.google-apps.spreadsheet");
    let (e, bytes) = read(&remote, &id).await;
    assert_eq!(e.name, "Budget.xlsx");
    assert_eq!(bytes, b"sheet");
    let forms = server
        .tree
        .put_typed("Survey", b"", "application/vnd.google-apps.form");
    assert_eq!(
        remote.download(&forms).await.err(),
        Some(DriveError::Unsupported("google_document"))
    );
    let expired = bragnan_drives::google::GoogleDrive::connect(&server.url, Zeroizing::new("old".into()))
        .await
        .unwrap();
    assert_eq!(expired.list("").await.err(), Some(DriveError::NeedsSignIn));
}

#[tokio::test]
async fn onedrive_drives() {
    let server = testing::graph(token_check()).await;
    fill(&server);
    let docs = server.tree.id("Docs").unwrap();
    let remote =
        bragnan_drives::onedrive::OneDrive::connect(&server.url, Zeroizing::new("good-token".into()))
            .await
            .unwrap();
    story(&remote, &server, &docs).await;
    // Downloads went to the pre-authenticated address, without the token.
    assert!(server.tree.log().iter().any(|l| l == "GET /download"));
    let expired = bragnan_drives::onedrive::OneDrive::connect(&server.url, Zeroizing::new("old".into()))
        .await
        .unwrap();
    assert_eq!(expired.list("").await.err(), Some(DriveError::NeedsSignIn));
}

#[tokio::test]
async fn dropbox_drives() {
    let server = testing::dropbox(token_check()).await;
    fill(&server);
    let remote = bragnan_drives::dropbox::Dropbox::connect(
        &server.url,
        &server.url,
        Zeroizing::new("good-token".into()),
    )
    .await
    .unwrap();
    story(&remote, &server, "Docs").await;
    // A name in use gets a new one on upload; a rename onto it is refused.
    let s = staged(b"x").await;
    let e = remote.upload("", "notes.md", &s).await.unwrap();
    s.discard().await;
    assert_eq!(e.name, "notes 1.md");
    assert_eq!(
        remote.rename(&e.id, "notes.md").await.err(),
        Some(DriveError::Exists)
    );
    remote.revoke().await.unwrap();
}

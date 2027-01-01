#![allow(clippy::unwrap_used, clippy::expect_used)]
//! `write_file` (ADR-0110): the assistant writes text files in Files. Every change is a version
//! more, and nothing is changed behind the person's back.

mod common;

use std::sync::Arc;

use bragnan_agent::tools::write_file::WRITE_FILE;
use bragnan_agent::tools::{Registry, ToolCtx, ToolError, ToolOutput};
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope};
use bragnan_files::{self as files, Limits, Stores, Upload, links};
use bragnan_storage::stage::stage_bytes;
use futures_util::StreamExt;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

const LIMITS: Limits = Limits {
    default_quota: None,
    scanning: false,
};

struct World {
    db: Db,
    stores: Arc<Stores>,
    tools: Registry,
}

impl World {
    async fn upload(&self, who: Scope, name: &str, replace: Option<Uuid>, bytes: &[u8]) -> files::File {
        let staged = stage_bytes(&self.stores.staging_dir(), bytes).await.unwrap();
        let up = Upload {
            name: name.into(),
            replace,
            ..Default::default()
        };
        let f = files::store_upload(&self.db, &self.stores, who, &up, &staged, LIMITS)
            .await
            .unwrap();
        staged.discard().await;
        f
    }

    async fn write(&self, who: Scope, run: Uuid, args: Value) -> Result<ToolOutput, String> {
        let ctx = ToolCtx {
            db: self.db.clone(),
            scope: who,
            run_id: run,
            step_id: Uuid::now_v7(),
            idempotency_key: "write".into(),
            cancel: CancellationToken::new(),
            embedder: None,
            envelope: common::env(),
            outside: false,
            plain: Default::default(),
        };
        match self.tools.get(WRITE_FILE).unwrap().call(ctx, args).await {
            Ok(out) => Ok(out),
            Err(ToolError::Invalid(m)) => Err(m),
            Err(e) => panic!("refused with words: {e:?}"),
        }
    }

    async fn content(&self, who: Scope, id: Uuid) -> (files::File, String) {
        let mut tx = self.db.scoped(who).await.unwrap();
        let file = files::get(&mut tx, id).await.unwrap();
        let d = files::download(&mut tx, id, None).await.unwrap();
        tx.commit().await.unwrap();
        let mut stream = files::open(&self.stores, self.db.system(), &d).await.unwrap();
        let mut bytes = Vec::new();
        while let Some(c) = stream.next().await {
            bytes.extend_from_slice(&c.unwrap());
        }
        (file, String::from_utf8(bytes).unwrap())
    }
}

#[tokio::test]
async fn text_files_are_written_and_changed_as_versions() {
    let db = fresh_db().await;
    let dir = std::env::temp_dir().join(format!("bragnan-write-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&dir).unwrap();
    let stores: Arc<Stores> = Stores::new(common::env(), dir);
    let tenant = Uuid::now_v7();
    let me = common::seed(&db, tenant, "ada@example.test", false).await;
    let other = common::seed(&db, tenant, "bob@example.test", false).await;
    let run = common::run_job(&db, me, "Write it down").await.run_id;
    let w = World {
        tools: Registry::builtin().with_file_writing(stores.clone(), LIMITS),
        db,
        stores,
    };

    // A new file, which says who made it.
    let out = w
        .write(
            me,
            run,
            json!({ "name": "plan.md", "text": "# Plan\n\n- one\n- two\n" }),
        )
        .await
        .unwrap();
    let id: Uuid = out
        .content
        .split("file id ")
        .nth(1)
        .and_then(|s| s.split('.').next()?.parse().ok())
        .unwrap();
    let (file, text) = w.content(me, id).await;
    assert_eq!(
        (file.name.as_str(), file.mime.as_str()),
        ("plan.md", "text/markdown")
    );
    assert_eq!(file.provenance["source"], "agent");
    assert!(out.content.contains("Made by Bragnan") && file.folder_id.is_some());
    assert_eq!(text, "# Plan\n\n- one\n- two\n");

    // A passage, then the whole text: a version more each time, under the same name.
    let id_text = id.to_string();
    let args = json!({ "file_id": id_text, "changes": [{ "find": "- two", "replace": "- two\n- three" }] });
    w.write(me, run, args).await.unwrap();
    let (file, text) = w.content(me, id).await;
    assert_eq!((file.current_version, file.name.as_str()), (2, "plan.md"));
    assert_eq!(text, "# Plan\n\n- one\n- two\n- three\n");
    w.write(me, run, json!({ "file_id": id_text, "text": "Done.\n" }))
        .await
        .unwrap();
    let (file, text) = w.content(me, id).await;
    assert_eq!((file.current_version, file.versions), (3, 3));
    assert_eq!(text, "Done.\n");

    // Refused, and nothing is saved: a passage that is not there, a file of someone else, a picture,
    // another encoding, and calls that do not say what to write.
    let theirs = w.upload(other, "theirs.txt", None, b"private").await;
    let picture = w
        .upload(me, "photo.png", None, b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
        .await;
    for (args, expected) in [
        (
            json!({ "file_id": id_text, "changes": [{ "find": "nowhere", "replace": "" }] }),
            "not in the file",
        ),
        (
            json!({ "file_id": theirs.id.to_string(), "text": "x" }),
            "No file with this id",
        ),
        (
            json!({ "file_id": picture.id.to_string(), "text": "x" }),
            "not a text file",
        ),
        (json!({ "file_id": id_text }), "either text"),
        (json!({ "name": "empty.txt" }), "needs name and text"),
        (json!({ "file_id": "plan.md", "text": "x" }), "id of a file"),
    ] {
        let said = w.write(me, run, args).await.unwrap_err();
        assert!(said.contains(expected), "{said}");
    }
    assert_eq!(w.content(me, id).await.0.current_version, 3);
}

#[tokio::test]
async fn a_file_shared_by_a_link_is_left_to_its_owner() {
    let db = fresh_db().await;
    let dir = std::env::temp_dir().join(format!("bragnan-write-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&dir).unwrap();
    let stores: Arc<Stores> = Stores::new(common::env(), dir);
    let me = common::seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let run = common::run_job(&db, me, "Change it").await.run_id;
    let w = World {
        tools: Registry::builtin().with_file_writing(stores.clone(), LIMITS),
        db,
        stores,
    };
    let f = w.upload(me, "public.txt", None, b"Hello").await;
    let mut tx = w.db.scoped(me).await.unwrap();
    let link = links::create(
        &mut tx,
        f.id,
        &links::NewLink {
            expires_in_hours: 1,
            max_downloads: None,
        },
        time::OffsetDateTime::now_utc(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let args = json!({ "file_id": f.id.to_string(), "text": "what only they should know" });
    let said = w.write(me, run, args.clone()).await.unwrap_err();
    assert!(said.contains("shared by a link"), "{said}");
    assert_eq!(w.content(me, f.id).await.1, "Hello");

    // The link is gone: the file is the person's alone again.
    let mut tx = w.db.scoped(me).await.unwrap();
    links::revoke(&mut tx, link.link.id).await.unwrap();
    tx.commit().await.unwrap();
    w.write(me, run, args).await.unwrap();
}

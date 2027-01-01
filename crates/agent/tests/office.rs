#![allow(clippy::unwrap_used, clippy::expect_used)]
//! `write_office_file` (ADR-0162), against PostgreSQL and real files: what is written is in Files, is read
//! back as what was asked, and is shown under the answer; a file of the person is never written over.

mod common;

use std::sync::Arc;

use bragnan_agent::tools::office::WRITE_OFFICE_FILE;
use bragnan_agent::tools::{Registry, ToolCtx, ToolError, ToolOutput};
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope};
use bragnan_files::{self as files, Limits, Stores, Upload, links};
use bragnan_memory::office;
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
    me: Scope,
    run: Uuid,
}

impl World {
    async fn new() -> Self {
        let db = fresh_db().await;
        let dir = std::env::temp_dir().join(format!("bragnan-office-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let stores: Arc<Stores> = Stores::new(common::env(), dir);
        let me = common::seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
        let run = common::run_job(&db, me, "Make me a file").await.run_id;
        Self {
            tools: Registry::builtin().with_file_writing(stores.clone(), LIMITS),
            db,
            stores,
            me,
            run,
        }
    }

    async fn upload(&self, name: &str, bytes: &[u8]) -> files::File {
        let staged = stage_bytes(&self.stores.staging_dir(), bytes).await.unwrap();
        let up = Upload {
            name: name.into(),
            ..Default::default()
        };
        let f = files::store_upload(&self.db, &self.stores, self.me, &up, &staged, LIMITS)
            .await
            .unwrap();
        staged.discard().await;
        f
    }

    async fn write(&self, args: Value) -> Result<ToolOutput, String> {
        let ctx = ToolCtx {
            db: self.db.clone(),
            scope: self.me,
            run_id: self.run,
            step_id: self.step().await,
            idempotency_key: "office".into(),
            cancel: CancellationToken::new(),
            embedder: None,
            envelope: common::env(),
            outside: false,
            plain: Default::default(),
        };
        match self.tools.get(WRITE_OFFICE_FILE).unwrap().call(ctx, args).await {
            Ok(out) => Ok(out),
            Err(ToolError::Invalid(m)) => Err(m),
            Err(e) => panic!("refused with words: {e:?}"),
        }
    }

    /// The event of a file names a step of the request.
    async fn step(&self) -> Uuid {
        let id = Uuid::now_v7();
        let mut tx = self.db.scoped(self.me).await.unwrap();
        sqlx::query(
            "INSERT INTO run_steps (id, tenant_id, run_id, kind, title) VALUES ($1, $2, $3, 'tool', 't')",
        )
        .bind(id)
        .bind(self.me.tenant_id)
        .bind(self.run)
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    }

    async fn content(&self, id: Uuid) -> (files::File, Vec<u8>) {
        let mut tx = self.db.scoped(self.me).await.unwrap();
        let file = files::get(&mut tx, id).await.unwrap();
        let d = files::download(&mut tx, id, None).await.unwrap();
        tx.commit().await.unwrap();
        let mut stream = files::open(&self.stores, self.db.system(), &d).await.unwrap();
        let mut bytes = Vec::new();
        while let Some(c) = stream.next().await {
            bytes.extend_from_slice(&c.unwrap());
        }
        (file, bytes)
    }
}

fn id(out: &ToolOutput) -> Uuid {
    out.subject.as_ref().unwrap().id.parse().unwrap()
}

/// A square of one colour.
fn square() -> Vec<u8> {
    let red = image::RgbImage::from_pixel(64, 32, image::Rgb([200, 30, 30]));
    let mut out = std::io::Cursor::new(Vec::new());
    red.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

#[tokio::test]
async fn the_three_kinds_are_written_in_files_and_shown() {
    let w = World::new().await;
    let picture = w.upload("logo.png", &square()).await;

    let text = format!(
        "# The plan\n\n## Why\n\nBecause.\n\n![Our logo](file:{})\n\n```view:chart\n{}\n```\n",
        picture.id,
        json!({ "type": "bar", "title": "Sales", "labels": ["a", "b"], "series": [{ "name": "x", "values": [1, 2] }] })
    );
    let out = w
        .write(json!({ "name": "The plan", "document": { "text": text } }))
        .await
        .unwrap();
    let (file, bytes) = w.content(id(&out)).await;
    assert_eq!(file.name, "The plan.docx");
    assert!(file.mime.ends_with("wordprocessingml.document"), "{}", file.mime);
    assert!(office::docx(&bytes).unwrap().0.contains("# Why"));
    let names = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
    let media = names
        .file_names()
        .filter(|n| n.as_ref().is_ok_and(|n| n.starts_with("word/media/")))
        .count();
    assert_eq!(media, 2, "the logo and the chart");

    let out = w
        .write(json!({ "name": "Deck.pptx", "look": "forest", "slides": [
            { "kind": "cover", "title": "The plan" },
            { "title": "Our logo", "picture": format!("file:{}", picture.id), "points": ["Red"] }
        ] }))
        .await
        .unwrap();
    let (_, bytes) = w.content(id(&out)).await;
    assert!(office::pptx(&bytes).unwrap().0.contains("Our logo"));

    let sheets = |price: f64| {
        json!([{
            "name": "Costs",
            "columns": [{ "title": "What" }, { "title": "Price", "format": "money", "currency": "€" }],
            "rows": [["Pen", price], ["Book", 12]],
            "total": "Total"
        }])
    };
    let out = w
        .write(json!({ "name": "Costs", "sheets": sheets(1.5) }))
        .await
        .unwrap();
    let costs = id(&out);
    let (_, bytes) = w.content(costs).await;
    assert!(office::xlsx(&bytes).unwrap().contains("Total | 13.5"));

    // Written again: a version more of the same file.
    w.write(json!({ "name": "Costs", "file_id": costs, "sheets": sheets(2.5) }))
        .await
        .unwrap();
    let (file, bytes) = w.content(costs).await;
    assert_eq!(file.current_version, 2);
    assert!(office::xlsx(&bytes).unwrap().contains("Total | 14.5"));

    let mut tx = w.db.scoped(w.me).await.unwrap();
    let shown: Vec<Value> = sqlx::query_scalar(
        "SELECT payload FROM run_events WHERE run_id = $1 AND type = 'media.created' ORDER BY seq",
    )
    .bind(w.run)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(shown.len(), 4);
    assert_eq!(shown[0]["files"][0]["name"], "The plan.docx");
}

#[tokio::test]
async fn a_file_of_the_person_or_one_that_is_shared_is_not_written_over() {
    let w = World::new().await;
    let one = json!({ "text": "# Mine\n\nWords." });
    let out = w.write(json!({ "name": "Mine", "document": one })).await.unwrap();
    let (_, bytes) = w.content(id(&out)).await;

    // The same bytes, sent by the person: theirs.
    let theirs = w.upload("Theirs.docx", &bytes).await;
    let why = w
        .write(json!({ "name": "Theirs", "file_id": theirs.id, "document": one }))
        .await
        .unwrap_err();
    assert!(why.contains("Write a new file"), "{why}");
    let why = w
        .write(json!({ "name": "Mine", "file_id": id(&out), "slides": [{ "kind": "cover", "title": "a" }] }))
        .await
        .unwrap_err();
    assert!(why.contains(".pptx"), "{why}");

    let mut tx = w.db.scoped(w.me).await.unwrap();
    let link = links::NewLink {
        expires_in_hours: 1,
        max_downloads: None,
    };
    links::create(&mut tx, id(&out), &link, time::OffsetDateTime::now_utc())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let why = w
        .write(json!({ "name": "Mine", "file_id": id(&out), "document": one }))
        .await
        .unwrap_err();
    assert!(why.contains("shared by a link"), "{why}");
}

#[tokio::test]
async fn what_cannot_be_written_is_said() {
    let w = World::new().await;
    let note = w.upload("note.txt", b"words").await;
    for (args, said) in [
        (json!({ "name": "a" }), "exactly one of"),
        (
            json!({ "name": "a", "document": { "text": format!("![x](file:{})", note.id) } }),
            "not a picture",
        ),
        (
            json!({ "name": "a", "document": { "text": "![x](https://example.test/x.png)" } }),
            "saved in Files first",
        ),
        (
            json!({ "name": "a", "sheets": [{ "name": "S", "columns": [{ "title": "a" }], "rows": [["=WEBSERVICE(\"https://example.test\")"]] }] }),
            "cell A2",
        ),
        (
            json!({ "name": "a", "slides": [{ "title": "Alone" }] }),
            "Slide 1",
        ),
    ] {
        let why = w.write(args).await.unwrap_err();
        assert!(why.contains(said), "{said}: {why}");
    }
}

#![allow(clippy::unwrap_used, clippy::expect_used)]
//! `look_in_folder` and `arrange_files` (ADR-0276): the assistant tidies Files as the person does in the explorer, asks before
//! something goes to another space, and never replaces a name by itself.

mod common;

use std::sync::Arc;

use bragnan_agent::tools::tidy_files::{ARRANGE_FILES, LOOK_IN_FOLDER};
use bragnan_agent::tools::{Registry, Risk, ToolCtx, ToolError, for_call};
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_files::{self as files, Limits, Stores, Upload};
use bragnan_storage::stage::stage_bytes;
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
    async fn upload(&self, name: &str) -> String {
        let staged = stage_bytes(&self.stores.staging_dir(), name.as_bytes())
            .await
            .unwrap();
        let up = Upload {
            name: name.into(),
            as_it_is: true,
            ..Default::default()
        };
        let f = files::store_upload(&self.db, &self.stores, self.me, &up, &staged, LIMITS)
            .await
            .unwrap();
        staged.discard().await;
        f.id.to_string()
    }

    fn ctx(&self) -> ToolCtx {
        ToolCtx {
            db: self.db.clone(),
            scope: self.me,
            run_id: self.run,
            step_id: Uuid::now_v7(),
            idempotency_key: "tidy".into(),
            cancel: CancellationToken::new(),
            embedder: None,
            envelope: common::env(),
            outside: false,
            plain: Default::default(),
        }
    }

    async fn call(&self, tool: &str, args: Value) -> Result<String, String> {
        match self.tools.get(tool).unwrap().call(self.ctx(), args).await {
            Ok(out) => Ok(out.content),
            Err(ToolError::Invalid(m)) => Err(m),
            Err(e) => panic!("refused without words: {e:?}"),
        }
    }

    async fn tidy(&self, args: Value) -> Result<String, String> {
        self.call(ARRANGE_FILES, args).await
    }

    async fn look(&self, args: Value) -> String {
        self.call(LOOK_IN_FOLDER, args).await.unwrap()
    }

    async fn folder(&self, name: &str, to: Option<&str>) -> String {
        let made = self
            .tidy(json!({ "action": "new_folder", "name": name, "to": to.unwrap_or("root") }))
            .await
            .unwrap();
        made.split(", id ")
            .nth(1)
            .unwrap()
            .trim_end_matches('.')
            .to_owned()
    }
}

async fn world() -> World {
    let db = fresh_db().await;
    let dir = std::env::temp_dir().join(format!("bragnan-tidy-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&dir).unwrap();
    let stores: Arc<Stores> = Stores::new(common::env(), dir);
    let me = common::seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let run = common::run_job(&db, me, "Tidy my files").await.run_id;
    let tools = Registry::builtin().with_file_writing(stores.clone(), LIMITS);
    World {
        db,
        stores,
        tools,
        me,
        run,
    }
}

#[tokio::test]
async fn files_are_put_in_folders_renamed_and_copied() {
    let w = world().await;
    let (a, b) = (w.upload("march.txt").await, w.upload("april.txt").await);
    let bills = w.folder("Bills", None).await;
    let year = w.folder("2027", Some(&bills)).await;

    let said = w
        .tidy(json!({ "action": "move", "items": [a, format!("/files/{b}")], "to": year }))
        .await
        .unwrap();
    assert!(
        said.starts_with("Moved 2 item(s)") && said.contains("“march.txt”"),
        "{said}"
    );
    let seen = w
        .look(json!({ "folder": format!("/files/folders/{year}") }))
        .await;
    assert!(seen.starts_with("In “Bills / 2027”"), "{seen}");
    assert!(seen.contains("march.txt") && seen.contains(&b), "{seen}");
    let first = w.look(json!({})).await;
    assert!(
        first.contains("folder “Bills”, 1 item(s)") && !first.contains("march.txt"),
        "{first}"
    );

    w.tidy(json!({ "action": "rename", "items": [a], "name": "2027-03.txt" }))
        .await
        .unwrap();
    w.tidy(json!({ "action": "rename", "items": [year], "name": "Year 2027" }))
        .await
        .unwrap();
    let copied = w
        .tidy(json!({ "action": "copy", "items": [a], "to": bills }))
        .await
        .unwrap();
    assert!(copied.contains("the copy is the file "), "{copied}");
    let seen = w.look(json!({ "folder": bills })).await;
    assert!(
        seen.contains("folder “Year 2027”") && seen.contains("2027-03.txt"),
        "{seen}"
    );
}

#[tokio::test]
async fn what_cannot_be_done_is_said_and_changes_nothing() {
    let w = world().await;
    let bills = w.folder("Bills", None).await;
    let inside = w.folder("Inside", Some(&bills)).await;
    let first = w.upload("march.txt").await;
    w.tidy(json!({ "action": "move", "items": [first], "to": bills }))
        .await
        .unwrap();
    let second = w.upload("march.txt").await;

    let taken = w
        .tidy(json!({ "action": "move", "items": [second], "to": bills }))
        .await
        .unwrap_err();
    assert!(
        taken.contains("already there: “march.txt”") && taken.contains("Nothing was done"),
        "{taken}"
    );
    assert!(w.look(json!({})).await.contains(&second));
    w.tidy(json!({ "action": "move", "items": [second], "to": bills, "when_taken": "replace" }))
        .await
        .unwrap();
    assert!(w.look(json!({ "trash": true })).await.contains(&first));
    // Out of the trash, its name is taken: it comes back all the same, or it is said why not.
    let back = w.tidy(json!({ "action": "restore", "items": [first] })).await;
    assert!(back.is_ok_and(|b| b.starts_with("Restored 1")));

    for (args, why) in [
        (
            json!({ "action": "move", "items": [bills], "to": inside }),
            "itself",
        ),
        (
            json!({ "action": "move", "items": [Uuid::now_v7().to_string()] }),
            "Nothing with this id",
        ),
        (json!({ "action": "move" }), "Say which"),
        (
            json!({ "action": "rename", "items": [first, second], "name": "x" }),
            "One thing",
        ),
        (json!({ "action": "new_folder", "name": "Bills" }), "already"),
    ] {
        let told = w.tidy(args.clone()).await.unwrap_err();
        assert!(told.contains(why), "{args}: {told}");
    }
}

#[tokio::test]
async fn another_space_is_named_and_asked_about() {
    let w = world().await;
    let club = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES ($1, $2, 'team', 'Club', $3)",
    )
    .bind(club)
    .bind(w.me.tenant_id)
    .bind(w.me.user_id)
    .execute(w.db.system())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, 'member')",
    )
    .bind(w.me.tenant_id)
    .bind(club)
    .bind(w.me.user_id)
    .execute(w.db.system())
    .await
    .unwrap();
    let mut tx = w.db.scoped(w.me).await.unwrap();
    let there = files::create_folder(&mut tx, Some(club), None, "Rules")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let file = w.upload("rules.txt").await;
    assert!(
        w.look(json!({}))
            .await
            .contains(&format!("Shared space “Club”: space id {club}"))
    );

    // A folder of the space alone is not enough: the call has to name the space, which is what asks.
    let quiet = json!({ "action": "move", "items": [file], "to": there.id.to_string() });
    let told = w.tidy(quiet.clone()).await.unwrap_err();
    assert!(
        told.contains("another space") && told.contains(&club.to_string()),
        "{told}"
    );

    let mut said = quiet.clone();
    said["space"] = json!(club.to_string());
    let tool = w.tools.get(ARRANGE_FILES).unwrap();
    assert_eq!(for_call(tool.as_ref(), &quiet).risk, Risk::Low);
    assert_eq!(for_call(tool.as_ref(), &said).risk, Risk::Sensitive);
    let words = tool.approval_words(&w.ctx(), &said).await.unwrap();
    assert!(
        words.contains("“Club”") && words.contains("“rules.txt”"),
        "{words}"
    );
    w.tidy(said).await.unwrap();
    let seen = w.look(json!({ "folder": there.id.to_string() })).await;
    assert!(seen.contains("rules.txt"), "{seen}");
}

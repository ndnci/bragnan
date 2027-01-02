//! What the user has, by its address (ADR-0277): `find_things` reads it, `delete_things` deletes it, and every deletion of the
//! API is done by a tool or says why not.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use bragnan_agent::runs::{self, StartRun};
use bragnan_agent::tools::{Registry, ToolCtx, ToolError, ToolOutput};
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_vault::store::{NewSecret, SecretKind};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use zeroize::Zeroizing;

mod common;
use common::{env, seed};

const KEY: &str = "nk-1234567890abcdef";

struct World {
    db: Db,
    me: Scope,
    space: Uuid,
    run: Uuid,
    registry: Registry,
}

impl World {
    async fn of(db: &Db, me: Scope) -> Self {
        let space =
            sqlx::query_scalar("SELECT id FROM workspaces WHERE created_by = $1 AND kind = 'personal'")
                .bind(me.user_id)
                .fetch_one(db.system())
                .await
                .unwrap();
        let start = StartRun {
            text: "x".into(),
            ..Default::default()
        };
        let (run, _) = runs::start(db, me, start).await.unwrap();
        Self {
            db: db.clone(),
            me,
            space,
            run: run.id,
            registry: Registry::builtin(),
        }
    }

    fn ctx(&self) -> ToolCtx {
        ToolCtx {
            db: self.db.clone(),
            scope: self.me,
            run_id: self.run,
            step_id: Uuid::now_v7(),
            idempotency_key: format!("{}:c1", self.run),
            cancel: CancellationToken::new(),
            embedder: None,
            envelope: env(),
            outside: false,
            plain: Default::default(),
        }
    }

    async fn call(&self, tool: &str, args: Value) -> Result<ToolOutput, ToolError> {
        self.registry.get(tool).unwrap().call(self.ctx(), args).await
    }

    async fn delete(&self, addresses: &[String]) -> Result<ToolOutput, ToolError> {
        self.call("delete_things", json!({ "addresses": addresses }))
            .await
    }

    /// Why the person would never be asked, or what they would read.
    async fn asked(&self, addresses: &[String]) -> Result<String, String> {
        let (tool, args) = (
            self.registry.get("delete_things").unwrap(),
            json!({ "addresses": addresses }),
        );
        match tool.refusal(&self.ctx(), &args).await {
            Some(no) => Err(no.told),
            None => Ok(tool.approval_words(&self.ctx(), &args).await.unwrap()),
        }
    }

    async fn secret(&self, name: &str) -> Uuid {
        let mut tx = self.db.scoped(self.me).await.unwrap();
        let new = NewSecret {
            workspace_id: self.space,
            kind: SecretKind::ApiKey,
            name: name.into(),
            metadata: json!({ "url": "https://api.example.org/" }),
            tags: vec![],
            fields: Zeroizing::new(json!({ "key": KEY }).to_string()),
            expires_at: None,
            rotate_after: None,
        };
        let meta = bragnan_vault::store::create(&mut tx, &env(), self.me, new)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        meta.id
    }

    async fn page(&self, name: &str) -> Uuid {
        let mut tx = self.db.scoped(self.me).await.unwrap();
        let req = serde_json::from_value(json!({ "name": name })).unwrap();
        let page = bragnan_pages::create(&mut tx, &req, &bragnan_pages::Here::assistant())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        page.id
    }

    async fn table(&self, name: &str) -> Uuid {
        let mut tx = self.db.scoped(self.me).await.unwrap();
        let req = serde_json::from_value(json!({
            "name": name,
            "fields": [{ "name": "Name", "kind": "text" }, { "name": "Price", "kind": "number" }]
        }))
        .unwrap();
        let table = bragnan_tables::create(&mut tx, bragnan_tables::Actor::user(self.me.user_id), req)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        table.table.id
    }

    async fn file(&self, name: &str) -> Uuid {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO files (id, tenant_id, workspace_id, name, mime, size, sha256, created_by)
             VALUES ($1, $2, $3, $4, 'text/plain', 1, repeat('0', 64), $5)",
        )
        .bind(id)
        .bind(self.me.tenant_id)
        .bind(self.space)
        .bind(name)
        .bind(self.me.user_id)
        .execute(self.db.system())
        .await
        .unwrap();
        id
    }

    async fn count(&self, of: &'static str) -> i64 {
        sqlx::query_scalar(of).fetch_one(self.db.system()).await.unwrap()
    }
}

#[tokio::test]
async fn an_address_that_is_pasted_says_what_it_is_and_never_a_secret() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let bob = seed(&db, ada.tenant_id, "bob@example.test", false).await;
    let (ada, bob) = (World::of(&db, ada).await, World::of(&db, bob).await);
    let key = ada.secret("Weather key").await;
    sqlx::query(
        "INSERT INTO api_connections (id, tenant_id, user_id, name, slug, setup, secret_id) VALUES ($1, $2, $3, 'Weather', 'weather', '{}', $4)",
    )
    .bind(Uuid::now_v7())
    .bind(ada.me.tenant_id)
    .bind(ada.me.user_id)
    .bind(key)
    .execute(db.system())
    .await
    .unwrap();

    let address = format!("https://bragnan.example.org/vault/{key}?from=mail");
    let seen = ada
        .call("find_things", json!({ "addresses": [address] }))
        .await
        .unwrap();
    for part in [
        "vault item “Weather key”",
        &format!("ID {key}"),
        "api.example.org",
        "used by: [\"Weather\"]",
    ] {
        assert!(seen.content.contains(part), "{part}: {}", seen.content);
    }
    assert!(!seen.content.contains(KEY));

    // By its name too, with the address that other tools take.
    let named = ada
        .call("find_things", json!({ "name": "weather" }))
        .await
        .unwrap();
    assert!(
        named.content.contains(&format!("/vault/{key}")),
        "{}",
        named.content
    );

    // Bob learns nothing, not even that it exists for somebody else.
    let theirs = bob
        .call("find_things", json!({ "addresses": [address] }))
        .await
        .unwrap();
    assert!(
        theirs.content.contains("nothing of the user is there"),
        "{}",
        theirs.content
    );
    assert!(!theirs.content.contains("Weather"));
    let why = bob.asked(&[format!("/vault/{key}")]).await.unwrap_err();
    assert!(why.contains("Nothing was deleted."), "{why}");
    assert!(bob.delete(&[format!("/vault/{key}")]).await.is_err());
    assert_eq!(ada.count("SELECT count(*) FROM secrets").await, 1);
}

#[tokio::test]
async fn every_sort_can_be_read() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let ada = World::of(&db, ada).await;
    // Each statement runs against the real database, whether or not something is there.
    let id = Uuid::now_v7();
    let all: Vec<String> = [
        "/requests/",
        "/pages/",
        "/inbox/",
        "/files/folders/",
        "/files/drives/",
        "/files/",
        "/memory/topics/",
        "/memory/knowledge/",
        "/memory/people/",
        "/vault/",
        "/tasks/",
        "/tables/",
        "/automations/",
        "/apps/drafts/",
        "/skills/",
        "/account/training/taught/",
        "/account/training/robots/",
        "/account/training/",
        "/account/computers/",
    ]
    .iter()
    .map(|p| format!("{p}{id}"))
    .chain([
        format!("/tables/{id}/rows/{id}"),
        format!("/tables/{id}/views/{id}"),
        "/apps/org.example.notes".into(),
        "/skills/packs/home".into(),
    ])
    .collect();
    let seen = ada
        .call("find_things", json!({ "addresses": all }))
        .await
        .unwrap();
    assert_eq!(
        seen.content.matches("nothing of the user is there").count(),
        all.len(),
        "{}",
        seen.content
    );
    let none = ada
        .call("find_things", json!({ "name": "100% _nothing_" }))
        .await
        .unwrap();
    assert!(
        none.content.contains("Nothing of the user is named"),
        "{}",
        none.content
    );
    // The request under way is one of them.
    let run = ada
        .call(
            "find_things",
            json!({ "addresses": [format!("/activity/{}", ada.run)] }),
        )
        .await
        .unwrap();
    assert!(run.content.contains("request “x”"), "{}", run.content);
}

#[tokio::test]
async fn several_things_go_at_once_or_none_does() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let ada = World::of(&db, ada).await;
    let (key, page, table, file) = (
        ada.secret("Old key").await,
        ada.page("Move").await,
        ada.table("Boxes").await,
        ada.file("list.txt").await,
    );
    let addresses = [
        format!("/vault/{key}"),
        format!("/pages/{page}"),
        format!("/tables/{table}"),
        format!("/files/{file}"),
    ];

    // The person reads each name, and what comes back.
    let words = ada.asked(&addresses).await.unwrap();
    for part in [
        "“Old key”, in the vault",
        "“Move”",
        "“Boxes”, with its 0 row(s)",
        "“list.txt”, to the trash",
        "The rest is deleted for good.",
    ] {
        assert!(words.contains(part), "{part}: {words}");
    }

    // One that is not there: nothing goes.
    let mut wrong = addresses.to_vec();
    wrong.push(format!("/vault/{}", Uuid::now_v7()));
    assert!(ada.asked(&wrong).await.is_err());
    assert!(ada.delete(&wrong).await.is_err());
    assert_eq!(ada.count("SELECT count(*) FROM secrets").await, 1);
    assert_eq!(ada.count("SELECT count(*) FROM pages").await, 1);

    // A task has a tool of its own, which is named.
    let why = ada
        .asked(&[format!("/tasks/{}", Uuid::now_v7())])
        .await
        .unwrap_err();
    assert!(why.contains("delete_task"), "{why}");

    // A column, by its key: the last one stays.
    ada.delete(&[format!("/tables/{table}#price")]).await.unwrap();
    assert_eq!(ada.count("SELECT count(*) FROM data_fields").await, 1);
    assert!(ada.delete(&[format!("/tables/{table}#name")]).await.is_err());

    ada.delete(&addresses).await.unwrap();
    assert_eq!(ada.count("SELECT count(*) FROM secrets").await, 0);
    assert_eq!(ada.count("SELECT count(*) FROM pages").await, 0);
    assert_eq!(ada.count("SELECT count(*) FROM data_tables").await, 0);
    assert_eq!(
        ada.count("SELECT count(*) FROM files WHERE deleted_at IS NOT NULL")
            .await,
        1
    );
    // In the trash already: it is not deleted a second time.
    assert!(ada.asked(&addresses[3..]).await.unwrap_err().contains("trash"));
}

/// What a tool does, or why the assistant does not: a new deletion of the API is written here before it can be merged.
const DONE_BY: &[(&str, &[&str])] = &[
    (
        "delete_things",
        &[
            "deleteVaultItem",
            "deleteAutomation",
            "deleteTable",
            "deleteTableField",
            "deleteTableView",
            "deletePage",
            "deleteEntity",
            "deleteSkill",
            "removePack",
            "uninstallApp",
            "deleteAppDraft",
            "deleteTraining",
            "deleteRobot",
            "deleteTeaching",
            "trashFile",
            "trashFolder",
        ],
    ),
    ("delete_task", &["deleteTask"]),
    ("delete_requests", &["deleteRun"]),
    ("forget_memory", &["forgetMemoryItem"]),
    ("change_page", &["deletePageTile"]),
    ("change_page_data", &["deletePageValue"]),
    // It names each person, and asks each time, whatever was accepted beforehand (ADR-0292).
    ("change_space_people", &["revokeInvitation", "removeMember"]),
    ("cancel_reminder", &["deleteReminder"]),
    ("drive_delete", &["deleteDriveItem"]),
    ("calendar_delete_event", &["deleteCalendarEvent"]),
    ("api_remove", &["deleteApiConnection"]),
    ("remove_mcp_server", &["deleteMcpServer"]),
    ("addresses_remove", &["removeOwnAddress"]),
    ("change_instance_setting", &["deleteInstanceSetting"]),
];

const NOT_DONE: &[(&str, &[&str])] = &[
    (
        "who can come in, and how: a page that tricks the assistant must never touch it",
        &[
            "removePasskey",
            "unlinkIdentity",
            "revokeApiToken",
            "revoke_session",
            "cancelPairing",
            "leaveComputer",
            "deleteRole",
            "revokeDirectoryKey",
            "resetToolPolicy",
            "revokeToolGrant",
            "deletePurchaseRule",
            "unshareVaultItem",
            "removeAutomationSignIn",
            "letSignIn",
            "deleteWayOut",
            "stopSharingHome",
            "leaveHome",
        ],
    ),
    (
        "an account or a service that is connected: its screen says what stops with it, and connecting it again asks for a password",
        &[
            "deleteOAuthConnection",
            "deleteMailAccount",
            "deleteCalendarAccount",
            "deleteContactAccount",
            "deleteChatLink",
            "deleteChatGroup",
            "deleteDrive",
            "disconnectGithub",
            "unlinkAppDraftGithub",
            "disconnectVaultSource",
            "disconnectCardIssuer",
            "forgetBankKey",
            "removeBankSource",
            "deletePushDevice",
            "forgetPhone",
            "clearAppSecret",
            "removeHomeHub",
        ],
    ),
    (
        "the instance, for everyone: administrators do it on its screen",
        &[
            "removeAppPackage",
            "unblockApp",
            "deleteProvider",
            "deleteModelPrice",
            "deleteStorageBackend",
            "removeSandboxMachine",
            "removeScienceKit",
            "removeInstanceDomain",
            "removeGithubApp",
            "disconnectPlatform",
            "deleteOutgoingEmail",
            "removeEmbeddingModel",
            "cancelLocalModel",
            "removeLocalModel",
            "removeLocalVoiceModel",
            "forgetWakePhrase",
        ],
    ),
    (
        "what cannot come back and holds much: its screen says all that goes with it",
        &[
            "forgetContext",
            "forgetSource",
            "removeKnowledgeDocument",
            "deleteFileForever",
            "deleteFileVersion",
            "deleteMemberBackup",
            "deleteHealthData",
            "deleteBrowserRecordings",
            "deletePrivateRequests",
            "deletePrivateRequest",
            "deleteAgentImportArchive",
            "deleteSpaceThread",
            "deleteHome",
        ],
    ),
    (
        "stops or puts away, and deletes nothing the user made",
        &[
            "cancelAgentImport",
            "cancelAgentImportRemote",
            "stopTableImport",
            "stopTaskWork",
            "putRequestCardAway",
            "deleteNotification",
            "forgetDataCopy",
            "clearModelChoice",
            "removeMemoryFolder",
            "closeServerTerminal",
        ],
    ),
    (
        "a preference, or a detail of something, one press away on its screen",
        &[
            "deleteBudget",
            "deleteLayout",
            "deleteOwnCheck",
            "removeMorningBrief",
            "forgetHabit",
            "forgetHabits",
            "forgetTopicCorrection",
            "forgetTopicCorrections",
            "forgetBrowserSite",
            "forgetBrowserSites",
            "deleteRelation",
            "deleteFileComment",
            "deleteFileRule",
            "deleteTaskList",
            "deleteTaskLabel",
            "deleteGoal",
            "removeTaskDependency",
            "removeTaskLink",
            "removeTaskReminder",
            "forgetAttendedCall",
            "deletePagePicture",
        ],
    ),
    (
        "what others see from outside: whoever shared it stops it",
        &[
            "revokeFileLink",
            "stopAnswerLink",
            "removePublicApp",
            "stopSharingPage",
            "removePublicPage",
        ],
    ),
];

#[test]
fn every_deletion_of_the_api_has_its_tool_or_its_reason() {
    let api: Value = serde_json::from_str(include_str!("../../../packages/sdk/openapi.json")).unwrap();
    let deletions: BTreeSet<&str> = api["paths"]
        .as_object()
        .unwrap()
        .values()
        .filter_map(|p| p["delete"]["operationId"].as_str())
        .collect();
    let mut known: BTreeMap<&str, &str> = BTreeMap::new();
    for (by, operations) in DONE_BY.iter().chain(NOT_DONE) {
        for o in *operations {
            assert_eq!(known.insert(o, by), None, "{o} is there twice");
        }
    }
    assert_eq!(
        known.keys().copied().collect::<BTreeSet<_>>(),
        deletions,
        "a deletion has a tool that does it, or a reason why the assistant does not"
    );
}

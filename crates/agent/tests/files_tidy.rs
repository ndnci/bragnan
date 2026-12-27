// The names of the folders in French. cspell:ignore Envoyés dans les Créés Reçus
#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Files kept tidy (ADR-0228): a folder for what the assistant makes and one for what is sent to it, where a file is
//! used, and what a conversation remembers of one that was deleted for good.

mod common;

use std::sync::Arc;

use bragnan_agent::habits;
use bragnan_agent::runs::{self, StartRun};
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_files::organize::{self, Mode, RuleInput};
use bragnan_files::places::{self, UsePlace, Uses};
use bragnan_files::{self as files, File, Limits, Patch, Stores, Upload};
use bragnan_storage::stage::stage_bytes;
use bragnan_tables::{self as tables, Actor, rows};
use serde_json::json;
use uuid::Uuid;

const LIMITS: Limits = Limits {
    default_quota: None,
    scanning: false,
};

struct Lab {
    db: Db,
    stores: Arc<Stores>,
}

impl Lab {
    async fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("bragnan-tidy-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        Self {
            db: fresh_db().await,
            stores: Stores::new(common::env(), dir),
        }
    }

    async fn upload(&self, who: Scope, up: Upload) -> File {
        let staged = stage_bytes(&self.stores.staging_dir(), up.name.as_bytes())
            .await
            .unwrap();
        let f = files::store_upload(&self.db, &self.stores, who, &up, &staged, LIMITS)
            .await
            .unwrap();
        staged.discard().await;
        f
    }

    async fn sent(&self, who: Scope, name: &str) -> File {
        let up = Upload {
            name: name.into(),
            for_message: true,
            ..Default::default()
        };
        self.upload(who, up).await
    }

    async fn made(&self, who: Scope, name: &str, run: Uuid) -> File {
        let up = Upload {
            name: name.into(),
            provenance: Some(json!({ "source": "agent", "run_id": run })),
            ..Default::default()
        };
        self.upload(who, up).await
    }

    /// A request with these files; its id and that of its message.
    async fn ask(&self, who: Scope, attachments: Vec<Uuid>) -> (Uuid, Uuid) {
        let input = StartRun {
            text: "Read this".into(),
            attachments,
            ..Default::default()
        };
        let (run, message) = runs::start(&self.db, who, input).await.unwrap();
        (run.id, message.id)
    }

    async fn folder_name(&self, who: Scope, f: &File) -> Option<String> {
        let mut tx = self.db.scoped(who).await.unwrap();
        let f = files::get(&mut tx, f.id).await.unwrap();
        match f.folder_id {
            Some(id) => Some(files::folder(&mut tx, id).await.unwrap().name),
            None => None,
        }
    }

    async fn sort(&self, who: Scope, on: bool) {
        sqlx::query(
            "UPDATE users SET preferences = preferences || jsonb_build_object('sort_files', $2) WHERE id = $1",
        )
        .bind(who.user_id)
        .bind(on)
        .execute(self.db.system())
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn files_go_with_those_like_them_when_nothing_says_better() {
    let lab = Lab::new().await;
    let me = common::seed(&lab.db, Uuid::now_v7(), "ada@example.test", false).await;
    sqlx::query("UPDATE users SET locale = 'fr' WHERE id = $1")
        .bind(me.user_id)
        .execute(lab.db.system())
        .await
        .unwrap();

    // Turned off, everything stays at the top; what is only put in Files always does.
    lab.sort(me, false).await;
    let before = lab.sent(me, "before.txt").await;
    let (run, _) = lab.ask(me, vec![before.id]).await;
    let mut early = lab.made(me, "early.txt", run).await;
    assert_eq!(habits::file_made(&lab.db, me, &mut early).await, None);
    assert_eq!((before.folder_id, early.folder_id), (None, None));
    lab.sort(me, true).await;
    let up = Upload {
        name: "mine.txt".into(),
        ..Default::default()
    };
    let mine = lab.upload(me, up).await;
    assert_eq!(mine.folder_id, None);

    let sent = lab.sent(me, "sent.txt").await;
    let place = "Envoyés dans les conversations";
    assert_eq!(lab.folder_name(me, &sent).await.as_deref(), Some(place));
    let mut made = lab.made(me, "made.txt", run).await;
    let filed = habits::file_made(&lab.db, me, &mut made).await.unwrap();
    assert_eq!(
        (filed.folder.as_str(), filed.learnt),
        ("Créés par Bragnan", false)
    );

    // What was there before moves when it is asked, and only what was made or sent.
    let mut tx = lab.db.scoped(me).await.unwrap();
    assert_eq!(places::places(&mut tx).await.unwrap().loose, 2);
    assert_eq!(places::tidy(&mut tx).await.unwrap(), 2);
    let now = places::places(&mut tx).await.unwrap();
    assert_eq!(now.loose, 0);
    let (sent_in, made_in) = (now.sent.unwrap(), now.made.unwrap());
    assert_eq!(
        files::get(&mut tx, before.id).await.unwrap().folder_id,
        Some(sent_in.id)
    );
    assert_eq!(
        files::get(&mut tx, early.id).await.unwrap().folder_id,
        Some(made_in.id)
    );
    assert_eq!(files::get(&mut tx, mine.id).await.unwrap().folder_id, None);

    // A folder is known by its role, not by its name.
    files::update_folder(&mut tx, sent_in.id, Some("Reçus"), None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let next = lab.sent(me, "sent.txt").await;
    assert_eq!(next.folder_id, Some(sent_in.id));
    assert_eq!(next.name, "sent (2).txt");

    // In the trash it is one folder among others, and another takes its place.
    let mut tx = lab.db.scoped(me).await.unwrap();
    files::trash_folder(&mut tx, sent_in.id).await.unwrap();
    tx.commit().await.unwrap();
    let after = lab.sent(me, "after.txt").await;
    assert_eq!(lab.folder_name(me, &after).await.as_deref(), Some(place));
    let mut tx = lab.db.scoped(me).await.unwrap();
    files::restore_folder(&mut tx, sent_in.id).await.unwrap();
    assert_ne!(
        places::places(&mut tx).await.unwrap().sent.unwrap().id,
        sent_in.id
    );

    // A rule comes first, and still sorts what is in these folders.
    let papers = files::create_folder(&mut tx, None, None, "Papers").await.unwrap();
    let rule = RuleInput {
        name: "Papers".into(),
        enabled: true,
        mode: Mode::Move,
        extensions: vec!["pdf".into()],
        target_folder_id: papers.id,
        ..Default::default()
    };
    let rule = organize::create_rule(&mut tx, &rule).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(lab.sent(me, "a.pdf").await.folder_id, Some(papers.id));
    let mut tx = lab.db.scoped(me).await.unwrap();
    let patch = Patch {
        name: Some("after.pdf".into()),
        ..Default::default()
    };
    files::update(&mut tx, after.id, &patch).await.unwrap();
    assert_eq!(organize::run_rule(&mut tx, rule.id).await.unwrap().moved, 1);
    assert_eq!(
        files::get(&mut tx, after.id).await.unwrap().folder_id,
        Some(papers.id)
    );
}

#[tokio::test]
async fn a_conversation_remembers_the_files_deleted_for_good() {
    let lab = Lab::new().await;
    let tenant = Uuid::now_v7();
    let me = common::seed(&lab.db, tenant, "ada@example.test", false).await;
    let other = common::seed(&lab.db, tenant, "bob@example.test", false).await;
    let (first, second, lost) = (
        lab.sent(me, "first.txt").await,
        lab.sent(me, "second.txt").await,
        lab.sent(me, "lost.txt").await,
    );
    let (run, message) = lab.ask(me, vec![first.id, lost.id, second.id]).await;
    let (again, _) = lab.ask(me, vec![lost.id]).await;
    let made = lab.made(me, "made.txt", run).await;

    let mut tx = lab.db.scoped(me).await.unwrap();
    let in_two = places::uses(&mut tx, lost.id).await.unwrap();
    assert_eq!((in_two.conversations, in_two.rows, in_two.robots), (2, 0, 0));
    // Each of them can be opened, the latest first.
    let place = |run: Uuid| UsePlace {
        kind: "conversation",
        title: Some("Read this".into()),
        within: None,
        link: Some(format!("/requests/{run}")),
        files: vec!["lost.txt".into()],
    };
    assert_eq!(in_two.places, [place(again), place(run)]);
    assert_eq!(places::uses(&mut tx, made.id).await.unwrap().conversations, 1);
    assert_eq!(places::trash_uses(&mut tx, None).await.unwrap(), Uses::default());

    // In the trash, it is still there and says since when.
    files::trash(&mut tx, lost.id).await.unwrap();
    files::trash(&mut tx, made.id).await.unwrap();
    let trash = places::trash_uses(&mut tx, None).await.unwrap();
    assert_eq!((trash.conversations, trash.places.len()), (2, 2));
    assert_eq!(trash.places[1].files, ["lost.txt", "made.txt"]);
    let sent = runs::sent_files(&mut tx, message).await.unwrap();
    assert_eq!(sent.len(), 3);
    assert!(sent[1].deleted_at.is_some() && !sent[1].gone);
    assert!(
        places::gone(&mut tx, lost.id).await.is_err(),
        "it can still be put back"
    );

    // Deleted for good, its place, its name and the day are left.
    files::delete_forever(&mut tx, lost.id).await.unwrap();
    assert_eq!(files::empty_trash(&mut tx, None).await.unwrap(), 1);
    tx.commit().await.unwrap();
    let mut tx = lab.db.scoped(me).await.unwrap();
    let sent = runs::sent_files(&mut tx, message).await.unwrap();
    let names: Vec<_> = sent.iter().map(|f| (f.name.as_str(), f.gone)).collect();
    assert_eq!(
        names,
        [("first.txt", false), ("lost.txt", true), ("second.txt", false)]
    );
    assert!(sent[1].deleted_at.is_some());
    // It keeps its number, so that the others keep theirs: "the third file" is still the same one.
    let run = runs::get(&mut tx, run).await.unwrap();
    let asked = runs::question(&mut tx, &run).await.unwrap().unwrap();
    assert_eq!(asked.attachments, [first.id, lost.id, second.id]);
    assert_eq!(places::gone(&mut tx, made.id).await.unwrap().name, "made.txt");
    drop(tx);

    // Nobody else learns that there was one, and nothing outlives the request.
    let mut tx = lab.db.scoped(other).await.unwrap();
    assert!(places::gone(&mut tx, made.id).await.is_err());
    drop(tx);
    let left = async || -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM run_files_gone")
            .fetch_one(lab.db.system())
            .await
            .unwrap()
    };
    assert_eq!(left().await, 3);
    sqlx::query("DELETE FROM conversations WHERE user_id = $1")
        .bind(me.user_id)
        .execute(lab.db.system())
        .await
        .unwrap();
    assert_eq!(left().await, 0);

    // A whole account goes with its files, without a word.
    lab.ask(me, vec![first.id]).await;
    sqlx::query("DELETE FROM workspaces WHERE created_by = $1")
        .bind(me.user_id)
        .execute(lab.db.system())
        .await
        .unwrap();
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(me.user_id)
        .execute(lab.db.system())
        .await
        .unwrap();
    assert_eq!(left().await, 0);
}

#[tokio::test]
async fn the_rows_and_the_private_requests_that_use_a_file_are_named() {
    let lab = Lab::new().await;
    let tenant = Uuid::now_v7();
    let me = common::seed(&lab.db, tenant, "ada@example.test", false).await;
    let other = common::seed(&lab.db, tenant, "bob@example.test", false).await;
    let quote = lab.sent(me, "quote.pdf").await;

    let mut tx = lab.db.scoped(me).await.unwrap();
    let actor = Actor::user(me.user_id);
    let columns = json!({ "name": "Works", "fields": [
        { "name": "Document", "kind": "file" }, { "name": "Room", "kind": "text" }
    ] });
    let table = tables::create(&mut tx, actor, serde_json::from_value(columns).unwrap())
        .await
        .unwrap()
        .table
        .id;
    let lines = json!({ "rows": [
        { "cells": { "Document": quote.id, "Room": "Kitchen" } }, { "cells": { "Room": "Attic" } }
    ] });
    let saved = rows::save(&mut tx, actor, table, serde_json::from_value(lines).unwrap())
        .await
        .unwrap();
    let uses = places::uses(&mut tx, quote.id).await.unwrap();
    let kitchen = UsePlace {
        kind: "row",
        title: Some("Kitchen".into()),
        within: Some("Works".into()),
        link: Some(format!("/tables/{table}/rows/{}", saved.created[0])),
        files: vec!["quote.pdf".into()],
    };
    assert_eq!((uses.conversations, uses.rows), (0, 1));
    assert_eq!(uses.places, [kitchen]);
    tx.commit().await.unwrap();

    // The words of a private request are not repeated; it can still be opened.
    let (run, message) = lab.ask(me, vec![quote.id]).await;
    sqlx::query("UPDATE messages SET ephemeral = true WHERE id = $1")
        .bind(message)
        .execute(lab.db.system())
        .await
        .unwrap();
    let mut tx = lab.db.scoped(me).await.unwrap();
    let uses = places::uses(&mut tx, quote.id).await.unwrap();
    assert_eq!((uses.conversations, uses.rows), (1, 1));
    assert_eq!(uses.places[0].title, None);
    assert_eq!(uses.places[0].link, Some(format!("/requests/{run}")));
    drop(tx);

    let mut tx = lab.db.scoped(other).await.unwrap();
    assert!(places::uses(&mut tx, quote.id).await.is_err());
}

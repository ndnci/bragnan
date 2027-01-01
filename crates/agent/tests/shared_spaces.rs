#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Shared spaces through the assistant (ADR-0292), against a real database: it makes one, invites people with the role of
//! the person and never more, puts a table there, and never tells the model the link that opens the door.

mod common;

use bragnan_agent::runs::{self, StartRun};
use bragnan_agent::tools::{Registry, ToolCtx};
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_identity::invitations;
use common::{env, seed};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

async fn ctx(db: &Db, me: Scope) -> ToolCtx {
    let input = StartRun {
        text: "Make a space for the book club".into(),
        ..Default::default()
    };
    let run = runs::start(db, me, input).await.unwrap().0.id;
    ToolCtx {
        db: db.clone(),
        scope: me,
        run_id: run,
        step_id: Uuid::now_v7(),
        idempotency_key: format!("{run}:c"),
        cancel: CancellationToken::new(),
        embedder: None,
        envelope: env(),
        outside: false,
        plain: Default::default(),
    }
}

async fn call(ctx: &ToolCtx, tool: &str, args: Value) -> Result<String, String> {
    let tools = Registry::builtin();
    let out = tools.get(tool).unwrap().call(ctx.clone(), args).await;
    out.map(|o| o.content).map_err(|e| format!("{e:?}"))
}

/// What the person would read before allowing it, or why it is refused before they are asked.
async fn asked(ctx: &ToolCtx, args: &Value) -> Result<Vec<(String, String)>, String> {
    let tools = Registry::builtin();
    let tool = tools.get("change_space_people").unwrap();
    if let Some(no) = tool.refusal(ctx, args).await {
        return Err(no.told);
    }
    let shown = tool.approval_shown(ctx, args).await.unwrap();
    Ok(shown.into_iter().map(|s| (s.name, s.text)).collect())
}

/// `who` accepts the only invitation that waits for them.
async fn accepts(db: &Db, who: Scope) {
    let mut tx = db.scoped(who).await.unwrap();
    let mine = invitations::list_mine(&mut tx, who).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(mine.len(), 1);
    invitations::accept_existing(db, who, None, Some(mine[0].id))
        .await
        .unwrap();
}

#[tokio::test]
async fn a_space_is_made_people_are_invited_and_share_a_table() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let ada = seed(&db, tenant, "ada@example.test", false).await;
    let sam = seed(&db, tenant, "sam@example.test", false).await;
    let ctx = ctx(&db, ada).await;

    assert!(
        call(&ctx, "list_spaces", json!({}))
            .await
            .unwrap()
            .contains("no space yet")
    );
    let made = call(
        &ctx,
        "change_space",
        json!({ "name": "Book club", "kind": "team" }),
    )
    .await
    .unwrap();
    assert!(made.contains("alone in it"), "{made}");
    // A second one of the same name is a mistake, not a wish.
    let again = call(&ctx, "change_space", json!({ "name": "book club" }))
        .await
        .unwrap_err();
    assert!(again.contains("already"), "{again}");

    let invite = json!({ "space": "Book club", "invite": [
        { "email": "Sam@example.test" }, { "email": "kim@example.test", "role": "viewer" }
    ] });
    let shown = asked(&ctx, &invite).await.unwrap();
    let is = |name: &str, text: &str| (name.to_owned(), text.to_owned());
    assert_eq!(
        shown,
        [
            is("space", "Book club"),
            is("space_invite_member", "sam@example.test"),
            is("space_invite_viewer", "kim@example.test"),
        ]
    );
    let told = call(&ctx, "change_space_people", invite).await.unwrap();
    // No outgoing email here: the person gives the link themself, and the model never sees it.
    assert!(
        told.contains("no email could leave") && told.contains("/account/people"),
        "{told}"
    );
    assert!(!told.contains("token") && !told.contains("/invite"), "{told}");
    let listed = call(&ctx, "list_spaces", json!({})).await.unwrap();
    assert!(listed.contains("kim@example.test: invited as viewer"), "{listed}");
    // The link opens that space, not the list of all of them.
    assert!(listed.contains("- [Book club](/spaces/"), "{listed}");
    accepts(&db, sam).await;

    let table = json!({ "name": "Books", "space": "Book club", "columns": [{ "name": "Title" }] });
    call(&ctx, "change_table", table).await.unwrap();
    let theirs = self::ctx(&db, sam).await;
    let seen = call(&theirs, "list_tables", json!({})).await.unwrap();
    assert!(
        seen.contains("Books") && seen.contains("shared in “Book club”"),
        "{seen}"
    );
    // Without a space, a table is the person's alone.
    call(&ctx, "change_table", json!({ "name": "Diary" }))
        .await
        .unwrap();
    assert!(
        !call(&theirs, "list_tables", json!({}))
            .await
            .unwrap()
            .contains("Diary")
    );
    let moved = call(
        &ctx,
        "change_table",
        json!({ "table": "Diary", "space": "Book club" }),
    )
    .await;
    assert!(moved.unwrap_err().contains("new table"));

    let change = json!({ "space": "Book club", "roles": [{ "person": "sam@example.test", "role": "viewer" }],
                         "cancel": ["kim@example.test"] });
    call(&ctx, "change_space_people", change).await.unwrap();
    let listed = call(&ctx, "list_spaces", json!({})).await.unwrap();
    assert!(
        listed.contains("<sam@example.test>: viewer") && !listed.contains("kim@"),
        "{listed}"
    );
    let remove = json!({ "space": "Book club", "remove": ["sam@example.test"] });
    call(&ctx, "change_space_people", remove).await.unwrap();
    assert!(
        !call(&ctx, "list_spaces", json!({}))
            .await
            .unwrap()
            .contains("sam@")
    );
}

#[tokio::test]
async fn the_assistant_does_no_more_than_the_person_may() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let ada = seed(&db, tenant, "ada@example.test", false).await;
    let sam = seed(&db, tenant, "sam@example.test", false).await;
    let ctx = ctx(&db, ada).await;
    call(&ctx, "change_space", json!({ "name": "Home", "kind": "family" }))
        .await
        .unwrap();
    let invite = json!({ "space": "Home", "invite": [{ "email": "sam@example.test" }] });
    call(&ctx, "change_space_people", invite.clone()).await.unwrap();
    accepts(&db, sam).await;
    assert!(asked(&ctx, &invite).await.unwrap_err().contains("already"));
    assert!(
        asked(&ctx, &json!({ "space": "Home", "remove": ["ada@example.test"] }))
            .await
            .is_err()
    );
    assert!(
        asked(&ctx, &json!({ "space": "Work", "remove": ["sam@example.test"] }))
            .await
            .is_err()
    );

    // A member chooses nobody, and the name is not theirs to change.
    let theirs = self::ctx(&db, sam).await;
    let kim = json!({ "space": "Home", "invite": [{ "email": "kim@example.test" }] });
    let no = asked(&theirs, &kim).await.unwrap_err();
    assert!(no.contains("only its owners and administrators"), "{no}");
    assert!(call(&theirs, "change_space_people", kim.clone()).await.is_err());
    assert!(
        call(
            &theirs,
            "change_space",
            json!({ "space": "Home", "name": "Ours" })
        )
        .await
        .is_err()
    );

    // Nor does what runs without the person.
    sqlx::query("UPDATE runs SET trigger = $2 WHERE id = $1")
        .bind(ctx.run_id)
        .bind(bragnan_agent::goals::TRIGGER)
        .execute(db.system())
        .await
        .unwrap();
    assert!(asked(&ctx, &kim).await.unwrap_err().contains("without the user"));
    assert!(
        call(&ctx, "change_space", json!({ "name": "Another" }))
            .await
            .is_err()
    );
}

/// Somebody the person already knows here is invited by their name: the model never reads an address it was not given (ADR-0302).
#[tokio::test]
async fn somebody_with_an_account_is_invited_by_name() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let ada = seed(&db, tenant, "ada@example.test", false).await;
    let eve = seed(&db, tenant, "eve@example.test", false).await;
    sqlx::query("UPDATE users SET display_name = 'Eve Moss' WHERE id = $1")
        .bind(eve.user_id)
        .execute(db.system())
        .await
        .unwrap();
    let ctx = ctx(&db, ada).await;
    for name in ["Book club", "Garden"] {
        call(&ctx, "change_space", json!({ "name": name })).await.unwrap();
    }
    let by_name =
        |space: &str| json!({ "space": space, "invite": [{ "name": "eve moss", "role": "viewer" }] });
    // A stranger is not found, and nobody is asked anything.
    let no = asked(&ctx, &by_name("Garden")).await.unwrap_err();
    assert!(no.contains("nobody called"), "{no}");
    assert!(!no.contains('@'), "{no}");
    assert!(
        asked(
            &ctx,
            &json!({ "space": "Garden", "invite": [{ "role": "viewer" }] })
        )
        .await
        .is_err()
    );

    let by_address = json!({ "space": "Book club", "invite": [{ "email": "eve@example.test" }] });
    call(&ctx, "change_space_people", by_address).await.unwrap();
    accepts(&db, eve).await;
    let shown = asked(&ctx, &by_name("Garden")).await.unwrap();
    assert!(
        shown.contains(&("space_invite_viewer".into(), "Eve Moss".into())),
        "{shown:?}"
    );
    let done = call(&ctx, "change_space_people", by_name("Garden"))
        .await
        .unwrap();
    assert!(done.contains("Eve Moss is invited"), "{done}");
    assert!(!done.contains('@'), "{done}");
    let told: Vec<String> = sqlx::query_scalar(
        "SELECT title FROM notifications WHERE user_id = $1 AND kind = 'space.invited' AND NOT settled",
    )
    .bind(eve.user_id)
    .fetch_all(db.system())
    .await
    .unwrap();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].ends_with("invites you to Garden"), "{told:?}");
    let list = call(&ctx, "list_spaces", json!({})).await.unwrap();
    assert!(list.contains("- Eve Moss: invited as viewer"), "{list}");
    // Cancelled by the same name.
    let cancel = json!({ "space": "Garden", "cancel": ["Eve Moss"] });
    call(&ctx, "change_space_people", cancel).await.unwrap();
    let mut tx = db.scoped(eve).await.unwrap();
    assert!(invitations::list_mine(&mut tx, eve).await.unwrap().is_empty());
}

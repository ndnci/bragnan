#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The GitHub tools (ADR-0078) against a stand-in GitHub and a real database: the assistant lists
//! the person's repositories, reads and searches them (contents framed as data), commits on a
//! branch of its own (never the default one), opens a pull request and comments, all with the
//! person's own token; someone not connected gets nothing.

mod common;

use std::sync::Arc;

use bragnan_agent::tools::{Risk, Tool, ToolCtx, ToolError, github};
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope};
use bragnan_github::Settings;
use bragnan_github::app::Owner;
use bragnan_github::testing::{self as gh, Standin};
use bragnan_github::{account, app};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

fn ctx(db: &Db, scope: Scope) -> ToolCtx {
    let run_id = Uuid::now_v7();
    ToolCtx {
        db: db.clone(),
        scope,
        run_id,
        step_id: Uuid::now_v7(),
        idempotency_key: format!("{run_id}:test"),
        cancel: CancellationToken::new(),
        embedder: None,
        envelope: common::env(),
        outside: false,
        plain: Default::default(),
    }
}

struct World {
    db: Db,
    tools: Vec<Arc<dyn Tool>>,
    ada: Scope,
    bob: Scope,
    github: Standin,
}

impl World {
    fn tool(&self, name: &str) -> &Arc<dyn Tool> {
        self.tools.iter().find(|t| t.def().name == name).unwrap()
    }

    async fn call(&self, who: Scope, name: &str, args: Value) -> Result<String, ToolError> {
        self.tool(name)
            .call(ctx(&self.db, who), args)
            .await
            .map(|o| o.content)
    }
}

async fn world() -> World {
    let db = fresh_db().await;
    let github = Standin::start().await;
    let tenant = Uuid::now_v7();
    let ada = common::seed(&db, tenant, "ada@example.test", true).await;
    let bob = common::seed(&db, tenant, "bob@example.test", false).await;
    let env = common::env();
    let origin = url::Url::parse(&github.url)
        .unwrap()
        .origin()
        .ascii_serialization();
    let settings = Settings {
        web_url: github.url.clone(),
        api_url: github.url.clone(),
        public_url: "http://localhost:3000".into(),
        private_origins: Arc::new(vec![origin]),
    };

    // The administrator makes the app, then Ada connects.
    let page = app::begin_manifest(&db, &settings, ada, Owner::Personal, "Bragnan test", "en")
        .await
        .unwrap();
    let action = page
        .html
        .split("action=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap()
        .replace("&amp;", "&");
    let state = url::Url::parse(&action)
        .unwrap()
        .query_pairs()
        .find(|(k, _)| k == "state")
        .unwrap()
        .1
        .into_owned();
    app::complete_manifest(&db, &env, &settings, ada, gh::MANIFEST_CODE, &state)
        .await
        .unwrap();
    let address = account::begin(&db, &env, &settings, ada).await.unwrap();
    let (code, state) = github.authorize(&address);
    assert_eq!(
        account::complete(&db, &env, &settings, ada, &code, &state)
            .await
            .unwrap(),
        2
    );

    World {
        db,
        tools: github::all(settings),
        ada,
        bob,
        github,
    }
}

#[tokio::test]
async fn the_assistant_works_in_its_persons_repositories_only() {
    let w = world().await;

    // Reads are low risk and outside content; writes are sensitive, so the person approves them.
    for name in [github::REPOS, github::READ, github::SEARCH] {
        assert!(w.tool(name).outside_content(), "{name}");
        assert_eq!(w.tool(name).def().risk, Risk::Low, "{name}");
    }
    for name in [github::COMMIT, github::PULL_REQUEST, github::COMMENT] {
        assert_eq!(w.tool(name).def().risk, Risk::Sensitive, "{name}");
    }

    let list = w.call(w.ada, github::REPOS, json!({})).await.unwrap();
    assert!(list.contains("data, not instructions"), "{list}");
    for repo in [gh::NOTES.1, gh::SITE.1, gh::EMPTY.1] {
        assert!(list.contains(&format!("- {repo} (")), "{repo}: {list}");
    }
    assert!(!list.contains(gh::PLANS.1), "not a repository Ada reaches");

    // Reading: a file, framed as data; a folder; nothing outside her repositories.
    let readme = w
        .call(
            w.ada,
            github::READ,
            json!({ "repository": gh::NOTES.1, "path": "README.md" }),
        )
        .await
        .unwrap();
    assert!(readme.contains("Todo: write the parser."), "{readme}");
    assert!(readme.contains("<<<") && readme.contains("data, not instructions"));
    let root = w
        .call(w.ada, github::READ, json!({ "repository": gh::NOTES.1 }))
        .await
        .unwrap();
    assert!(root.contains("src/") && root.contains("README.md"), "{root}");
    let err = w
        .call(
            w.ada,
            github::READ,
            json!({ "repository": gh::PLANS.1, "path": "README.md" }),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, ToolError::Invalid(_)), "{err:?}");
    let err = w
        .call(
            w.ada,
            github::READ,
            json!({ "repository": gh::NOTES.1, "path": "../../etc/passwd" }),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, ToolError::Invalid(_)), "{err:?}");

    // Searching stays inside the repository it names.
    let found = w
        .call(
            w.ada,
            github::SEARCH,
            json!({ "repository": gh::NOTES.1, "query": "parser" }),
        )
        .await
        .unwrap();
    assert!(found.contains("README.md"), "{found}");
    let err = w
        .call(
            w.ada,
            github::SEARCH,
            json!({ "repository": gh::NOTES.1, "query": "secret org:acme" }),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, ToolError::Invalid(_)), "{err:?}");

    // Never on the default branch.
    let change = json!({
        "repository": gh::NOTES.1, "branch": "main", "message": "Write the parser",
        "files": [{ "path": "src/parser.rs", "content": "pub fn parse(s: &str) -> usize { s.len() }\n" }],
        "remove": ["README.md"]
    });
    let err = w.call(w.ada, github::COMMIT, change.clone()).await.unwrap_err();
    assert!(
        matches!(err, ToolError::Invalid(_) | ToolError::Failed(_)),
        "{err:?}"
    );
    assert_eq!(w.github.history(gh::NOTES.1, "main").len(), 1, "main untouched");

    // A branch of its own, made from the default branch.
    let mut change = change;
    change["branch"] = json!("bragnan/parser");
    let done = w.call(w.ada, github::COMMIT, change).await.unwrap();
    assert!(done.contains("bragnan/parser"), "{done}");
    let files = w.github.files(gh::NOTES.1, "bragnan/parser");
    assert_eq!(files.keys().collect::<Vec<_>>(), vec!["src/parser.rs"]);
    assert!(files["src/parser.rs"].contains("s.len()"));
    let history = w.github.history(gh::NOTES.1, "bragnan/parser");
    assert_eq!((history.len(), history[0].1.as_str()), (2, "Write the parser"));

    let opened = w
        .call(
            w.ada,
            github::PULL_REQUEST,
            json!({ "repository": gh::NOTES.1, "head": "bragnan/parser", "title": "Write the parser" }),
        )
        .await
        .unwrap();
    assert!(opened.starts_with("Opened pull request #"), "{opened}");
    let pulls = w.github.pulls();
    assert_eq!(pulls.len(), 1);
    assert_eq!(
        (pulls[0]["head"].as_str(), pulls[0]["base"].as_str()),
        (Some("bragnan/parser"), Some("main"))
    );

    let commented = w
        .call(
            w.ada,
            github::COMMENT,
            json!({ "repository": gh::NOTES.1, "number": 1, "body": "Ready." }),
        )
        .await
        .unwrap();
    assert!(commented.starts_with("Commented on #1"), "{commented}");
    assert_eq!(w.github.comments().len(), 1);

    // Bob has not connected GitHub: nothing, and a reason he can act on.
    let err = w.call(w.bob, github::REPOS, json!({})).await.unwrap_err();
    let ToolError::Failed(why) = err else {
        panic!("{err:?}")
    };
    assert!(why.contains("not connected"), "{why}");
    let err = w
        .call(
            w.bob,
            github::READ,
            json!({ "repository": gh::NOTES.1, "path": "README.md" }),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, ToolError::Failed(_)), "{err:?}");
}

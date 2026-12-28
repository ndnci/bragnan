#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Imports from other agents (ADR-0055): realistic OpenClaw, Hermes Agent and Claude Code folders
//! and a ChatGPT export (`tests/fixtures/imports`) are archived, previewed and imported. Every
//! secret in the fixtures is made up. The repository ignores `.env` files, so the fixtures keep
//! them as `dot.env`; Hermes Agent's SQLite store is kept as SQL (`state.sql`) and built here.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bragnan_agent::imports::digest::Choice as Read;
use bragnan_agent::imports::job::Asked;
use bragnan_agent::imports::reading;
use bragnan_agent::imports::{self, AgentImport, Choice, Imports, LeftOut, Part, Platform};
use bragnan_agent::runs::{self, StartRun};
use bragnan_core::config::Mode;
use bragnan_core::error::ErrorKind;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_files::{Limits, Stores};
use bragnan_storage::stage::stage_bytes;
use uuid::Uuid;

const SECRET_VALUES: [&str; 7] = [
    "fixture-openrouter-value-0001",
    "fixture-telegram-value-0002",
    "fixture-anthropic-value-0003",
    "fixture-openai-value-0004",
    "fixture-telegram-value-0005",
    "fixture-mail-value-0006",
    "fixture-anthropic-value-0007",
];

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/imports")
        .join(name)
}

fn walk(dir: &Path, base: &Path, out: &mut Vec<(String, PathBuf)>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().collect();
    entries.sort_by_key(|e| e.path());
    for e in entries {
        let p = e.path();
        if p.is_dir() {
            walk(&p, base, out);
        } else {
            let rel = p.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
            out.push((rel, p));
        }
    }
}

fn sqlite_from(sql_file: &Path) -> Vec<u8> {
    let path = std::env::temp_dir().join(format!("bragnan-state-{}.db", Uuid::now_v7()));
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch(&std::fs::read_to_string(sql_file).unwrap())
        .unwrap();
    drop(conn);
    let bytes = std::fs::read(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    bytes
}

/// A fixture tree as a zip archive, the way a person would pack the folder.
fn archive(name: &str) -> Vec<u8> {
    let mut files = Vec::new();
    walk(&fixture(name), &fixture(name), &mut files);
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (rel, path) in files {
        let (rel, bytes) = if rel.ends_with("/dot.env") {
            (rel.replace("/dot.env", "/.env"), std::fs::read(&path).unwrap())
        } else if rel.ends_with("/state.sql") {
            (rel.replace("/state.sql", "/state.db"), sqlite_from(&path))
        } else {
            (rel, std::fs::read(&path).unwrap())
        };
        z.start_file(rel, zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(&bytes).unwrap();
    }
    z.finish().unwrap().into_inner()
}

struct World {
    db: Db,
    x: Imports,
    me: Scope,
}

async fn world() -> World {
    let db = fresh_db().await;
    let dir = std::env::temp_dir().join(format!("bragnan-imports-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&dir).unwrap();
    let stores: Arc<Stores> = Stores::new(common::env(), dir);
    let me = common::seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let x = Imports {
        db: db.clone(),
        stores,
        env: common::env(),
        mode: Mode::Test,
        limits: Limits {
            default_quota: None,
            scanning: false,
        },
    };
    World { db, x, me }
}

fn asked(secrets: &[Choice], read: &Read, skip: &[Part]) -> Asked {
    Asked {
        secrets: secrets.to_vec(),
        digest: read.clone(),
        skip: skip.to_vec(),
        ..Asked::default()
    }
}

/// Starts an import, then does the worker's part.
async fn run_import(
    x: &Imports,
    me: Scope,
    id: Uuid,
    secrets: &[Choice],
    read: &Read,
) -> Result<AgentImport, bragnan_core::Error> {
    let started = imports::start(x, me, id, &asked(secrets, read, &[])).await?;
    assert_eq!(started.status, "running");
    imports::job::carry_out(x, me, id).await?;
    let mut tx = x.db.scoped(me).await?;
    imports::get(&mut tx, id).await
}

async fn upload(w: &World, name: &str) -> AgentImport {
    let staged = stage_bytes(&w.x.stores.staging_dir(), &archive(name))
        .await
        .unwrap();
    let archive_path = staged.path.clone();
    let preview = imports::create(&w.x, w.me, &staged, Some(format!("{name}.zip")))
        .await
        .unwrap();
    assert!(!archive_path.exists(), "the archive is deleted once unpacked");
    preview
}

fn no_secret_in(what: &str, text: &str) {
    for v in SECRET_VALUES {
        assert!(!text.contains(v), "{what} holds a secret value");
    }
    for v in ["fixture-access", "fixture-refresh", "fixture-password-not-real"] {
        assert!(!text.contains(v), "{what} holds a login");
    }
}

/// The memory documents an import added, by origin, with their text.
async fn documents_of(w: &World, origin_prefix: &str) -> Vec<(String, String)> {
    let mut tx = w.db.scoped(w.me).await.unwrap();
    sqlx::query_as(
        "SELECT origin, convert_from(raw, 'UTF8') FROM sources WHERE origin LIKE $1 AND kind = 'import'
         ORDER BY origin",
    )
    .bind(format!("{origin_prefix}%"))
    .fetch_all(&mut *tx)
    .await
    .unwrap()
}

fn has_document(docs: &[(String, String)], origin: &str, text: &str) -> bool {
    docs.iter().any(|(o, t)| o == origin && t.contains(text))
}

/// Where the files are, with the moment of the import taken out of the name of its folder.
async fn file_paths(w: &World) -> Vec<String> {
    let mut tx = w.db.scoped(w.me).await.unwrap();
    let dated = |path: String| {
        let Some((folder, rest)) = path.strip_prefix("Imports/").and_then(|p| p.split_once('/')) else {
            return path;
        };
        let (name, when) = folder.split_at(folder.len() - " 2026-12-28 15.04".len());
        assert!(
            when.chars().filter(char::is_ascii_digit).count() == 12 && when.contains('.'),
            "{folder}"
        );
        format!("Imports/{name}/{rest}")
    };
    let paths: Vec<String> = sqlx::query_scalar(
        "WITH RECURSIVE tree(id, path) AS (
             SELECT id, name FROM folders WHERE parent_id IS NULL AND deleted_at IS NULL
             UNION ALL SELECT f.id, t.path || '/' || f.name FROM folders f JOIN tree t ON f.parent_id = t.id
         )
         SELECT t.path || '/' || fi.name FROM files fi JOIN tree t ON t.id = fi.folder_id ORDER BY 1",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    paths.into_iter().map(dated).collect()
}

#[tokio::test]
async fn an_openclaw_folder_is_previewed_then_imported_where_each_part_belongs() {
    let w = world().await;
    let p = upload(&w, "openclaw").await;
    assert_eq!(p.platform, Platform::Openclaw);
    assert_eq!(p.status, "previewed");
    let preview = serde_json::to_string(&p.preview).unwrap();
    no_secret_in("the preview", &preview);

    // The preview says what goes where.
    let instr: Vec<&str> = p.preview.instructions.iter().map(|d| d.path.as_str()).collect();
    assert_eq!(
        instr,
        [
            ".openclaw/workspace/AGENTS.md",
            ".openclaw/workspace/IDENTITY.md",
            ".openclaw/workspace/SOUL.md"
        ]
    );
    let mem: Vec<(&str, &str)> = p
        .preview
        .memory
        .iter()
        .map(|d| (d.path.as_str(), d.layer.as_str()))
        .collect();
    assert_eq!(
        mem,
        [
            (".openclaw/workspace/MEMORY.md", "semantic"),
            (".openclaw/workspace/USER.md", "profile"),
            (".openclaw/workspace/memory/2026-11-01.md", "episodic"),
        ]
    );
    assert_eq!(p.preview.skills.len(), 1);
    assert_eq!(p.preview.skills[0].name.as_deref(), Some("weekly-review"));
    assert_eq!(p.preview.conversations[0].conversations, 1);
    assert_eq!(p.preview.conversations[0].messages, 3);
    let secrets: Vec<(&str, &str, Option<&str>, Option<&str>)> = p
        .preview
        .secrets
        .iter()
        .map(|s| {
            (
                s.name.as_str(),
                s.masked.as_str(),
                s.provider.as_deref(),
                s.channel.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        secrets,
        [
            (
                "profiles.anthropic:default.key",
                "••••0003",
                Some("anthropic"),
                None
            ),
            ("channels.telegram.botToken", "••••0002", None, Some("telegram")),
            ("OPENROUTER_API_KEY", "••••0001", Some("openrouter"), None),
        ]
    );
    let logins: Vec<(&str, &str)> = p
        .preview
        .logins
        .iter()
        .map(|n| (n.path.as_str(), n.reason.as_str()))
        .collect();
    assert_eq!(
        logins,
        [
            (
                ".openclaw/agents/main/agent/auth-profiles.json#profiles.openai-codex:default",
                "subscription_login"
            ),
            (".openclaw/credentials/oauth.json", "login_state"),
        ]
    );
    let not: Vec<(&str, &str)> = p
        .preview
        .not_imported
        .iter()
        .map(|n| (n.path.as_str(), n.reason.as_str()))
        .collect();
    for expected in [
        (".openclaw/agents/main/agent/auth-profiles.json", "holds_secret"),
        (".openclaw/openclaw.json", "holds_secret"),
        (".openclaw/memory/main.sqlite", "derived_index"),
        (".openclaw/workspace/notes/server.md", "holds_secret"),
    ] {
        assert!(not.contains(&expected), "{expected:?} in {not:?}");
    }
    let files: Vec<&str> = p.preview.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(
        files,
        [
            ".openclaw/agents/main/sessions/sessions.json",
            ".openclaw/workspace/AGENTS.md",
            ".openclaw/workspace/IDENTITY.md",
            ".openclaw/workspace/SOUL.md",
            ".openclaw/workspace/notes/ideas.md",
            ".openclaw/workspace/skills/weekly-review/assets/template.txt",
        ]
    );

    // Nothing is imported by the preview.
    assert!(documents_of(&w, "import:openclaw").await.is_empty());

    // The run: the OpenRouter key becomes a model provider, the bot token goes to the vault,
    // the Anthropic key is left out.
    let done = run_import(
        &w.x,
        w.me,
        p.id,
        &[
            Choice {
                id: "s2".into(),
                as_provider: false,
            },
            Choice {
                id: "s3".into(),
                as_provider: true,
            },
        ],
        &Read::default(),
    )
    .await
    .unwrap();
    assert_eq!(done.status, "done");
    assert!(
        !imports::dir_of(&w.x.stores, p.id).exists(),
        "the unpacked files are deleted"
    );
    let r = done.report.clone().unwrap();
    no_secret_in("the report", &serde_json::to_string(&r).unwrap());
    assert_eq!(r.error, None);
    assert_eq!(r.instructions, 3);
    assert_eq!(r.memory_documents, 3);
    assert_eq!(r.documents, 2);
    assert_eq!(r.conversations, 1);
    assert_eq!(r.messages, 3);
    assert_eq!(r.files_copied, 6);
    let outcomes: Vec<(&str, &str)> = r
        .secrets
        .iter()
        .map(|s| (s.id.as_str(), s.outcome.as_str()))
        .collect();
    assert_eq!(
        outcomes,
        [("s1", "not_chosen"), ("s2", "vault"), ("s3", "provider")]
    );

    // Instructions and memory files are memory documents now, read later (ADR-0056); a copied
    // document memory can read is one too. Nothing was chosen to be read here.
    let docs = documents_of(&w, "import:openclaw/").await;
    assert!(has_document(
        &docs,
        "import:openclaw/.openclaw/workspace/AGENTS.md",
        "Never send an email without asking first."
    ));
    assert!(has_document(
        &docs,
        "import:openclaw/.openclaw/workspace/USER.md",
        "Prefers tea over coffee."
    ));
    assert!(has_document(
        &docs,
        "import:openclaw/.openclaw/workspace/memory/2026-11-01.md",
        "Ada asked to be reminded to call the bank on Monday."
    ));
    assert!(has_document(
        &docs,
        "import:openclaw/.openclaw/workspace/notes/ideas.md",
        ""
    ));
    no_secret_in("the memory documents", &format!("{docs:?}"));
    assert_eq!(done.digest.status, "none");
    let memory_items: i64 = {
        let mut tx = w.db.scoped(w.me).await.unwrap();
        sqlx::query_scalar("SELECT count(*) FROM memory_items")
            .fetch_one(&mut *tx)
            .await
            .unwrap()
    };
    assert_eq!(memory_items, 0, "only reading teaches memory");

    let mut tx = w.db.scoped(w.me).await.unwrap();
    let skill: (String, String) = sqlx::query_as("SELECT name, status::text FROM skills")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(skill, ("weekly-review".into(), "review".into()));
    let provider: (String, String) =
        sqlx::query_as("SELECT kind, label FROM model_providers WHERE owner_user_id = $1")
            .bind(w.me.user_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(provider, ("openrouter".into(), "OpenRouter (OpenClaw)".into()));
    let item: (String, String, Vec<String>) =
        sqlx::query_as("SELECT kind::text, name, tags FROM secrets WHERE kind = 'api_key'")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(
        item,
        (
            "api_key".into(),
            "channels.telegram.botToken (OpenClaw)".into(),
            vec!["imported".into(), "openclaw".into()]
        )
    );
    let stored: String = sqlx::query_scalar("SELECT report::text FROM agent_imports WHERE id = $1")
        .bind(p.id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    no_secret_in("the stored report", &stored);
    let conv: (Option<String>, Option<String>, i64) = sqlx::query_as(
        "SELECT c.imported_from, c.title, (SELECT count(*) FROM messages m WHERE m.conversation_id = c.id)
         FROM conversations c WHERE c.import_key IS NOT NULL",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(
        conv,
        (
            Some("openclaw".into()),
            Some("Can you plan my week? Gym on Tuesday and Thursday.".into()),
            3
        )
    );
    drop(tx);

    let files = file_paths(&w).await;
    assert!(
        files.contains(&"Imports/OpenClaw/.openclaw/workspace/notes/ideas.md".to_owned()),
        "{files:?}"
    );
    assert!(
        !files
            .iter()
            .any(|f| f.ends_with("server.md") || f.ends_with("openclaw.json"))
    );

    // An import runs once.
    let again = run_import(&w.x, w.me, p.id, &[], &Read::default())
        .await
        .unwrap_err();
    assert_eq!(again.kind, ErrorKind::Conflict);
}

#[tokio::test]
async fn a_skill_whose_name_is_taken_comes_under_another_one() {
    let w = world().await;
    let mut tx = w.db.scoped(w.me).await.unwrap();
    let draft = bragnan_agent::skills::Draft {
        name: "weekly-review".into(),
        description: "Mine".into(),
        instructions: "Do it my way.".into(),
        tools: Vec::new(),
    };
    bragnan_agent::skills::create(&mut tx, w.me, draft, "user", serde_json::json!({}))
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let p = upload(&w, "openclaw").await;
    let done = run_import(&w.x, w.me, p.id, &[], &Read::default()).await.unwrap();
    let skill = &done.report.unwrap().skills[0];
    assert_eq!(skill.name.as_deref(), Some("weekly-review-openclaw"));
    assert!(
        skill.skill_id.is_some() && skill.error.is_none(),
        "{:?}",
        skill.error
    );
    let mut tx = w.db.scoped(w.me).await.unwrap();
    let names: Vec<String> = sqlx::query_scalar("SELECT name FROM skills ORDER BY name")
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    assert_eq!(names, ["weekly-review", "weekly-review-openclaw"]);
}

#[tokio::test]
async fn hermes_claude_code_and_chatgpt_archives_are_imported_too() {
    let w = world().await;

    let hermes = upload(&w, "hermes").await;
    assert_eq!(hermes.platform, Platform::Hermes);
    assert_eq!(hermes.preview.conversations[0].conversations, 2);
    let names: Vec<(&str, Option<&str>)> = hermes
        .preview
        .secrets
        .iter()
        .map(|s| (s.name.as_str(), s.provider.as_deref()))
        .collect();
    assert_eq!(
        names,
        [
            ("OPENAI_API_KEY", Some("openai")),
            ("TELEGRAM_BOT_TOKEN", None),
            ("MAIL_PASSWORD", None)
        ]
    );
    assert_eq!(hermes.preview.secrets[2].kind, imports::SecretKind::Login);
    assert!(
        hermes
            .preview
            .logins
            .iter()
            .any(|l| l.path == ".hermes/auth.json")
    );
    assert!(
        hermes
            .preview
            .files
            .iter()
            .any(|f| f.path == ".hermes/config.yaml"),
        "no secret in it"
    );
    let r = run_import(
        &w.x,
        w.me,
        hermes.id,
        &[Choice {
            id: "s3".into(),
            as_provider: false,
        }],
        &Read::default(),
    )
    .await
    .unwrap()
    .report
    .unwrap();
    assert_eq!((r.conversations, r.messages), (2, 5));
    let check = r.check.as_ref().unwrap();
    assert!(check.whole, "{check:?}");
    assert!(
        check
            .lines
            .iter()
            .any(|l| l.what == "messages" && l.expected == 5 && l.there == 5)
    );
    assert_eq!(r.skills[0].name.as_deref(), Some("inbox-zero"));
    assert!(r.skills[0].skill_id.is_some());
    assert_eq!(r.secrets[2].outcome, "vault");
    let docs = documents_of(&w, "import:hermes/").await;
    assert!(has_document(
        &docs,
        "import:hermes/.hermes/memories/USER.md",
        "Ada's time zone is Europe/Paris."
    ));
    assert!(has_document(
        &docs,
        "import:hermes/.hermes/memories/MEMORY.md",
        "The team stand-up is at 9:30 on weekdays."
    ));

    let claude = upload(&w, "claude-code").await;
    assert_eq!(claude.platform, Platform::ClaudeCode);
    assert!(
        claude
            .preview
            .logins
            .iter()
            .any(|l| l.path == ".claude/.credentials.json" && l.reason == "subscription_login")
    );
    assert_eq!(claude.preview.secrets.len(), 1);
    let r = run_import(&w.x, w.me, claude.id, &[], &Read::default())
        .await
        .unwrap()
        .report
        .unwrap();
    assert_eq!(r.secrets[0].outcome, "not_chosen");
    assert_eq!((r.conversations, r.messages), (1, 3));
    assert_eq!(r.instructions, 1);
    let docs = documents_of(&w, "import:claude_code/").await;
    assert!(
        docs.iter()
            .any(|(_, t)| t.contains("Write the failing test before fixing a bug."))
    );
    assert!(docs.iter().any(|(_, t)| t.contains("Ada is a backend developer")));
    let files = file_paths(&w).await;
    for f in [
        "Imports/Claude Code/.claude/agents/reviewer.md",
        "Imports/Claude Code/.claude/commands/ship.md",
    ] {
        assert!(files.contains(&f.to_owned()), "{f} in {files:?}");
    }
    assert!(
        !files
            .iter()
            .any(|f| f.ends_with("settings.json") || f.ends_with("credentials.json"))
    );

    // ChatGPT, twice: the second time adds nothing.
    let chatgpt = upload(&w, "chatgpt").await;
    assert_eq!(chatgpt.platform, Platform::Chatgpt);
    let r = run_import(&w.x, w.me, chatgpt.id, &[], &Read::default())
        .await
        .unwrap()
        .report
        .unwrap();
    assert_eq!((r.conversations, r.messages), (2, 5));
    assert_eq!(r.files_copied, 4);
    let again = upload(&w, "chatgpt").await;
    let r = run_import(&w.x, w.me, again.id, &[], &Read::default())
        .await
        .unwrap()
        .report
        .unwrap();
    assert_eq!((r.conversations, r.conversation_duplicates), (0, 2));
}

#[tokio::test]
async fn imported_conversations_are_read_only_and_never_continued() {
    let w = world().await;
    let p = upload(&w, "chatgpt").await;
    run_import(&w.x, w.me, p.id, &[], &Read::default()).await.unwrap();
    let mut tx = w.db.scoped(w.me).await.unwrap();
    let imported: Uuid =
        sqlx::query_scalar("SELECT id FROM conversations WHERE imported_from = 'chatgpt' LIMIT 1")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    // Even when it is the most recent conversation.
    sqlx::query("UPDATE conversations SET updated_at = now() + interval '1 hour' WHERE id = $1")
        .bind(imported)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let refused = runs::start(
        &w.db,
        w.me,
        StartRun {
            text: "Continue".into(),
            conversation_id: Some(imported),
            ..Default::default()
        },
    )
    .await
    .unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Conflict);

    let (run, _) = runs::start(
        &w.db,
        w.me,
        StartRun {
            text: "Hello".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_ne!(run.conversation_id, imported);
    let listed = {
        let mut tx = w.db.scoped(w.me).await.unwrap();
        runs::conversations(&mut tx, 50).await.unwrap()
    };
    let marked: Vec<Option<&str>> = listed.iter().map(|c| c.imported_from.as_deref()).collect();
    assert!(marked.contains(&Some("chatgpt")) && marked.contains(&None));
}

#[tokio::test]
async fn unknown_archives_are_refused_and_previews_can_be_cancelled() {
    let w = world().await;
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    z.start_file("notes/todo.txt", zip::write::SimpleFileOptions::default())
        .unwrap();
    z.write_all(b"buy milk").unwrap();
    let bytes = z.finish().unwrap().into_inner();
    let staged = stage_bytes(&w.x.stores.staging_dir(), &bytes).await.unwrap();
    let e = imports::create(&w.x, w.me, &staged, None).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::Validation);
    let left: Vec<_> = std::fs::read_dir(w.x.stores.staging_dir().join("imports"))
        .unwrap()
        .flatten()
        .collect();
    assert!(left.is_empty(), "nothing is left behind");

    let p = upload(&w, "claude-code").await;
    assert!(imports::dir_of(&w.x.stores, p.id).exists());
    let other = common::seed(&w.db, Uuid::now_v7(), "bob@example.test", false).await;
    let theirs = imports::cancel(&w.x, other, p.id).await.unwrap_err();
    assert_eq!(theirs.kind, ErrorKind::NotFound, "an import is its person's only");
    let cancelled = imports::cancel(&w.x, w.me, p.id).await.unwrap();
    assert_eq!(cancelled.status, "cancelled");
    assert!(!imports::dir_of(&w.x.stores, p.id).exists());
    assert_eq!(
        run_import(&w.x, w.me, p.id, &[], &Read::default())
            .await
            .unwrap_err()
            .kind,
        ErrorKind::Conflict
    );
}

/// The names of the automations of the person, with whether they run.
async fn automations_of(w: &World) -> Vec<(String, bool)> {
    let mut tx = w.db.scoped(w.me).await.unwrap();
    sqlx::query_as("SELECT name, status = 'active' FROM automations ORDER BY name")
        .fetch_all(&mut *tx)
        .await
        .unwrap()
}

#[tokio::test]
async fn an_import_goes_on_from_its_archive_and_every_word_can_be_read() {
    let w = world().await;
    let p = upload(&w, "hermes").await;
    assert!(p.archive_bytes.is_some_and(|b| b > 0));
    imports::start(&w.x, w.me, p.id, &Asked::default()).await.unwrap();
    // The server started again: what was unpacked is gone, the archive is not.
    tokio::fs::remove_dir_all(imports::dir_of(&w.x.stores, p.id))
        .await
        .unwrap();
    imports::job::carry_out(&w.x, w.me, p.id).await.unwrap();
    // The same job, delivered twice, does nothing more.
    imports::job::carry_out(&w.x, w.me, p.id).await.unwrap();
    let mut tx = w.db.scoped(w.me).await.unwrap();
    let done = imports::get(&mut tx, p.id).await.unwrap();
    assert_eq!(done.status, "done");
    assert!(done.steps.iter().all(|s| s.state == "done"), "{:?}", done.steps);
    assert!(done.report.unwrap().check.unwrap().whole);

    // Nothing starts by itself: the other assistant may still be running.
    let automations = automations_of(&w).await;
    assert!(!automations.is_empty());
    assert!(automations.iter().all(|(_, on)| !on), "{automations:?}");

    // Every conversation is there, page after page, and is found by its words.
    let ask = |search: Option<&str>, before, limit| reading::Asked {
        search: search.map(str::to_owned),
        before,
        limit: Some(limit),
        ..reading::Asked::default()
    };
    let first = reading::conversations(&mut tx, &ask(None, None, 1))
        .await
        .unwrap();
    assert_eq!((first.conversations.len(), first.total, first.more), (1, 2, true));
    let next = reading::conversations(&mut tx, &ask(None, Some(first.conversations[0].id), 1))
        .await
        .unwrap();
    assert_eq!((next.conversations.len(), next.more), (1, false));
    assert_ne!(next.conversations[0].id, first.conversations[0].id);
    let found = reading::conversations(&mut tx, &ask(Some("MIGRATION test"), None, 10))
        .await
        .unwrap();
    assert_eq!(found.conversations.len(), 1);
    let atlas = &found.conversations[0];
    assert_eq!(atlas.title.as_deref(), Some("Atlas release checklist"));
    let one = reading::messages(&mut tx, atlas.id, None, Some(2)).await.unwrap();
    assert!(one.more);
    let two = reading::messages(&mut tx, atlas.id, Some(one.messages[1].id), Some(2))
        .await
        .unwrap();
    assert_eq!((two.messages.len(), two.more), (1, false));
    let steps = &two.messages[0].extra.as_ref().unwrap().steps;
    assert_eq!(steps[0].output.as_deref(), Some(r#"{"results": []}"#));
    drop(tx);

    // The archive comes back as it was sent, until its owner deletes it.
    let mut file = imports::job::archive_file(&w.x, w.me, p.id).await.unwrap();
    let mut back = Vec::new();
    tokio::io::AsyncReadExt::read_to_end(&mut file, &mut back)
        .await
        .unwrap();
    assert_eq!(back.len() as i64, p.archive_bytes.unwrap());
    assert_eq!(&back[..2], b"PK");
    let after = imports::forget_archive(&w.x, w.me, p.id).await.unwrap();
    assert_eq!(after.archive_bytes, None);
    let gone = imports::job::archive_file(&w.x, w.me, p.id).await.unwrap_err();
    assert_eq!(gone.kind, ErrorKind::Conflict);

    // The same archive again adds nothing twice.
    let again = upload(&w, "hermes").await;
    let r = run_import(&w.x, w.me, again.id, &[], &Read::default())
        .await
        .unwrap()
        .report
        .unwrap();
    assert_eq!((r.conversations, r.automations), (0, 0));
    assert!(r.check.unwrap().whole);
    assert_eq!(automations_of(&w).await, automations);
}

#[tokio::test]
async fn what_is_left_aside_comes_later_from_the_same_archive() {
    let w = world().await;
    let p = upload(&w, "hermes").await;
    let files = p.preview.files_total;
    let talks: usize = p
        .preview
        .conversations
        .iter()
        .map(|c| c.conversations + c.branches)
        .sum();
    assert!(files > 0 && talks > 0 && !p.preview.automations.is_empty());
    let read = Read {
        documents: true,
        conversations: 50,
        ..Read::default()
    };
    let run = async |skip: &[Part]| {
        imports::start(&w.x, w.me, p.id, &asked(&[], &read, skip)).await?;
        imports::job::carry_out(&w.x, w.me, p.id).await?;
        let mut tx = w.db.scoped(w.me).await?;
        imports::get(&mut tx, p.id).await
    };

    let first = run(&[Part::Files, Part::Conversations, Part::Automations])
        .await
        .unwrap();
    let r = first.report.unwrap();
    assert_eq!(
        r.left_out,
        [
            LeftOut {
                part: Part::Conversations,
                count: talks
            },
            LeftOut {
                part: Part::Automations,
                count: p.preview.automations.len() + p.preview.programs.len()
            },
            LeftOut {
                part: Part::Files,
                count: files
            },
        ]
    );
    assert_eq!((r.conversations, r.files_copied, r.automations), (0, 0, 0));
    assert!(r.memory_documents + r.instructions > 0);
    // Nothing is missing: it was asked for.
    assert!(r.check.unwrap().whole);
    assert!(automations_of(&w).await.is_empty());
    let read_first = first.digest.total;
    assert!(read_first > 0);

    // The conversations, then their files: the messages find them.
    let second = run(&[Part::Files]).await.unwrap();
    let r = second.report.unwrap();
    assert_eq!(
        r.left_out,
        [LeftOut {
            part: Part::Files,
            count: files
        }]
    );
    assert!(r.conversations > 0 && r.check.unwrap().whole);
    assert!(second.digest.total > read_first, "the reading goes on with them");
    let third = run(&[]).await.unwrap();
    let r = third.report.unwrap();
    assert!(r.left_out.is_empty() && r.check.unwrap().whole);
    assert_eq!(r.files_copied, files);
    assert_eq!(third.digest.total, second.digest.total, "nothing is read twice");

    // It is all there: there is nothing more to take.
    let over = run(&[]).await.unwrap_err();
    assert_eq!(over.kind, ErrorKind::Conflict);
    let mut tx = w.db.scoped(w.me).await.unwrap();
    let all = reading::conversations(&mut tx, &reading::Asked::default())
        .await
        .unwrap();
    assert_eq!(all.total, 2);
    tx.commit().await.unwrap();

    // Only a key that was left aside, once it is ticked. What is there already is not made twice.
    let ticked = [Choice {
        id: "s3".into(),
        as_provider: false,
    }];
    let before = count(&w, "SELECT count(*) FROM conversations").await;
    let automations = automations_of(&w).await.len();
    let keys = run_import(&w.x, w.me, p.id, &ticked, &read).await.unwrap();
    let r = keys.report.unwrap();
    assert_eq!(r.secrets[2].outcome, "vault");
    assert!(r.check.unwrap().whole);
    assert_eq!(count(&w, "SELECT count(*) FROM conversations").await, before);
    assert_eq!(automations_of(&w).await.len(), automations);

    // Each time had its own backup before it, and undoing takes away what all of them brought.
    let saved = [first.backup_id, second.backup_id, third.backup_id];
    assert!(saved.iter().all(Option::is_some));
    assert!(saved[0] != saved[1] && saved[1] != saved[2]);
    imports::undo::start(&w.x, w.me, p.id).await.unwrap();
    imports::undo::carry_out(&w.x, w.me, p.id).await.unwrap();
    assert!(automations_of(&w).await.is_empty());
    assert_eq!(count(&w, "SELECT count(*) FROM conversations").await, 0);
    assert_eq!(
        count(&w, "SELECT count(*) FROM files WHERE deleted_at IS NULL").await,
        0
    );
}

#[tokio::test]
async fn a_picture_that_comes_after_its_conversation_is_shown_in_it() {
    let w = world().await;
    let p = upload(&w, "chatgpt").await;
    let shown = async || -> Vec<Option<String>> {
        bragnan_db::sqlx::query_scalar(
            "SELECT a->>'file_id' FROM messages m, jsonb_array_elements(m.imported->'attachments') a
             WHERE a->>'path' IS NOT NULL",
        )
        .fetch_all(w.db.system())
        .await
        .unwrap()
    };
    for (skip, there) in [(&[Part::Files][..], false), (&[], true)] {
        imports::start(&w.x, w.me, p.id, &asked(&[], &Read::default(), skip))
            .await
            .unwrap();
        imports::job::carry_out(&w.x, w.me, p.id).await.unwrap();
        let pictures = shown().await;
        assert!(!pictures.is_empty());
        assert!(pictures.iter().all(|id| id.is_some() == there), "{pictures:?}");
    }
}

/// What the person has, by table, as it is; files aside, which go to the trash.
async fn all_they_have(w: &World) -> BTreeMap<&'static str, BTreeSet<String>> {
    let mut out = BTreeMap::new();
    for t in bragnan_backups::tables::TABLES {
        if matches!(t.name, "files" | "folders" | "file_versions") {
            continue;
        }
        let rows: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT to_jsonb(x)::text FROM {} x",
            t.name
        )))
        .fetch_all(w.db.system())
        .await
        .unwrap();
        out.insert(t.name, rows.into_iter().collect());
    }
    out
}

async fn count(w: &World, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(w.db.system()).await.unwrap()
}

/// Everything is backed up before an import, and all it brought can be taken away again, and nothing else.
#[tokio::test]
async fn an_import_is_undone_whole_and_can_be_done_again() {
    let w = world().await;
    let backups = bragnan_backups::Backups {
        db: w.db.clone(),
        stores: w.x.stores.clone(),
        env: w.x.env.clone(),
    };
    let mut tx = w.db.scoped(w.me).await.unwrap();
    bragnan_tasks::create(
        &mut tx,
        bragnan_tasks::Actor::user(w.me.user_id),
        bragnan_tasks::NewTask {
            workspace_id: None,
            title: "Mine from before".into(),
            fields: bragnan_tasks::Fields::default(),
            proposed: false,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let before = all_they_have(&w).await;

    let p = upload(&w, "hermes").await;
    let secrets: Vec<Choice> = p
        .preview
        .secrets
        .iter()
        .map(|s| Choice {
            id: s.id.clone(),
            as_provider: true,
        })
        .collect();
    assert!(!secrets.is_empty());
    let done = run_import(&w.x, w.me, p.id, &secrets, &Read::default())
        .await
        .unwrap();
    assert_eq!(
        (done.steps[0].id.as_str(), done.steps[0].state.as_str()),
        ("backup", "done")
    );
    let first = all_they_have(&w).await;
    assert_ne!(before, first);
    let mut tx = w.db.scoped(w.me).await.unwrap();
    let saved = bragnan_backups::get(&mut tx, done.backup_id.unwrap())
        .await
        .unwrap();
    assert_eq!(saved.reason, bragnan_backups::Reason::BeforeImport);
    assert_eq!(
        (saved.counts.tasks, saved.counts.conversations),
        (1, 0),
        "of before the import"
    );
    tx.commit().await.unwrap();
    let files = count(&w, "SELECT count(*) FROM files WHERE deleted_at IS NULL").await;
    assert!(files > 0);

    let started = imports::undo::start(&w.x, w.me, p.id).await.unwrap();
    assert_eq!(started.status, "undoing");
    imports::undo::carry_out(&w.x, w.me, p.id).await.unwrap();
    // The same job, delivered twice, does nothing more.
    imports::undo::carry_out(&w.x, w.me, p.id).await.unwrap();
    let mut tx = w.db.scoped(w.me).await.unwrap();
    let undone = imports::get(&mut tx, p.id).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(undone.status, "undone");
    assert!(undone.archive_bytes.is_some(), "the archive stays");
    for (table, rows) in &before {
        assert_eq!(rows, &all_they_have(&w).await[table], "{table}");
    }
    assert_eq!(
        count(&w, "SELECT count(*) FROM files WHERE deleted_at IS NULL").await
            + count(&w, "SELECT count(*) FROM folders WHERE deleted_at IS NULL").await,
        0,
        "in the trash, with their folders"
    );
    let e = imports::undo::start(&w.x, w.me, p.id).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::Conflict);

    // The same import once more, from the archive that stayed.
    let again = run_import(&w.x, w.me, p.id, &secrets, &Read::default())
        .await
        .unwrap();
    let (a, b) = (done.report.unwrap(), again.report.unwrap());
    assert_eq!(
        (
            a.conversations,
            a.messages,
            a.files_copied,
            a.automations,
            a.documents
        ),
        (
            b.conversations,
            b.messages,
            b.files_copied,
            b.automations,
            b.documents
        )
    );
    assert!(b.check.unwrap().whole);

    // Going back to before it was undone: the import is there again, and can be undone.
    let r = bragnan_backups::go_back(&backups, w.me, undone.undo_backup_id.unwrap())
        .await
        .unwrap();
    let refused = runs::start(
        &w.db,
        w.me,
        StartRun {
            text: "Hello".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Conflict, "nothing starts meanwhile");
    bragnan_backups::carry_out(&backups, w.me, r.id).await.unwrap();
    let now = all_they_have(&w).await;
    for (table, rows) in &first {
        if !matches!(*table, "secrets" | "model_providers") {
            assert_eq!(rows, &now[table], "{table}");
        }
    }
    imports::undo::start(&w.x, w.me, p.id).await.unwrap();
    imports::undo::carry_out(&w.x, w.me, p.id).await.unwrap();
    assert_eq!(before, all_they_have(&w).await);
}

/// The names of the folders in `parent`, or at the top.
async fn folders_in(w: &World, parent: Option<Uuid>) -> Vec<String> {
    let mut tx = w.db.scoped(w.me).await.unwrap();
    sqlx::query_scalar(
        "SELECT name FROM folders WHERE parent_id IS NOT DISTINCT FROM $1 AND deleted_at IS NULL
         ORDER BY created_at, id",
    )
    .bind(parent)
    .fetch_all(&mut *tx)
    .await
    .unwrap()
}

/// Brings one archive in, whose import was made at a known moment.
async fn brought(w: &World, name: &str, folder: Option<Uuid>) -> Result<AgentImport, bragnan_core::Error> {
    let p = upload(w, name).await;
    sqlx::query("UPDATE agent_imports SET created_at = '2026-12-28T06:04:59Z' WHERE id = $1")
        .bind(p.id)
        .execute(w.db.system())
        .await
        .unwrap();
    let asked = Asked {
        folder,
        ..Asked::default()
    };
    imports::start(&w.x, w.me, p.id, &asked).await?;
    imports::job::carry_out(&w.x, w.me, p.id).await?;
    let mut tx = w.db.scoped(w.me).await?;
    imports::get(&mut tx, p.id).await
}

#[tokio::test]
async fn each_import_has_its_own_folder_where_the_person_wants_it() {
    let w = world().await;
    sqlx::query("UPDATE users SET timezone = 'Asia/Tokyo' WHERE id = $1")
        .bind(w.me.user_id)
        .execute(w.db.system())
        .await
        .unwrap();
    let mine = {
        let mut tx = w.db.scoped(w.me).await.unwrap();
        let f = bragnan_files::create_folder(&mut tx, None, None, "Old lives")
            .await
            .unwrap();
        tx.commit().await.unwrap();
        f.id
    };
    let first = brought(&w, "hermes", Some(mine)).await.unwrap();
    let r = first.report.unwrap();
    assert!(r.files_copied > 0 && r.files_known == 0 && r.check.unwrap().whole);
    // In the time of the person, not of the server.
    assert_eq!(
        folders_in(&w, Some(mine)).await,
        ["Hermes Agent 2026-12-28 15.04"]
    );
    // Another one at the same minute does not go into the first.
    brought(&w, "claude-code", Some(mine)).await.unwrap();
    assert_eq!(folders_in(&w, Some(mine)).await.len(), 2);

    // The same archive again: its files are there, and no second folder is made for them.
    let files = "SELECT count(*) FROM files WHERE deleted_at IS NULL";
    let before = count(&w, files).await;
    let again = brought(&w, "hermes", None).await.unwrap();
    let known = again.report.unwrap();
    assert_eq!(
        (known.files_copied, known.files_known),
        (r.files_copied, r.files_copied)
    );
    assert!(known.folder_id.is_none() && known.check.unwrap().whole);
    assert_eq!(count(&w, files).await, before);
    // Undoing it takes away what it brought, which is none of them.
    imports::undo::start(&w.x, w.me, again.id).await.unwrap();
    imports::undo::carry_out(&w.x, w.me, again.id).await.unwrap();
    assert_eq!(count(&w, files).await, before);

    // A folder that is not theirs, or is gone.
    let e = brought(&w, "hermes", Some(Uuid::now_v7())).await.unwrap_err();
    assert_eq!(
        (e.fields[0].field.as_str(), e.fields[0].code.as_str()),
        ("folder", "invalid")
    );
}

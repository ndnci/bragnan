#![allow(clippy::unwrap_used, clippy::expect_used)]
// Sample text in other languages, on purpose. cspell:ignore Moreaux
//! Memory against a real database: versioning and contradictions, forgetting, ingestion and
//! hybrid search with isolation, routing, people, the graph and export/import.

use bragnan_core::config::Mode;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_memory::embed::{HashEmbedder, embed_pending};
use bragnan_memory::extract::{Kind, extract};
use bragnan_memory::graph::{EntityRef, GraphQuery};
use bragnan_memory::router::{Decision, RouteInput};
use bragnan_memory::search::{HitKind, Query, Strategy};
use bragnan_memory::store::{ListFilter, MemoryPatch, NewMemory, Remembered};
use bragnan_memory::{contexts, export, forget, graph, ingest, people, router, search, store};
use uuid::Uuid;

async fn seed(db: &Db, tenant: Uuid, email: &str) -> (Scope, Uuid) {
    let (user, ws, agent) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let pool = db.system();
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, 't') ON CONFLICT DO NOTHING")
        .bind(tenant)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO users (id, tenant_id, email, display_name, locale) VALUES ($1, $2, $3, 'Ada', 'en')",
    )
    .bind(user)
    .bind(tenant)
    .bind(email)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES ($1, $2, 'personal', 'P', $3)",
    )
    .bind(ws)
    .bind(tenant)
    .bind(user)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, 'owner')",
    )
    .bind(tenant)
    .bind(ws)
    .bind(user)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO agents (id, tenant_id, workspace_id, owner_user_id) VALUES ($1, $2, $3, $4)")
        .bind(agent)
        .bind(tenant)
        .bind(ws)
        .bind(user)
        .execute(pool)
        .await
        .unwrap();
    (
        Scope {
            tenant_id: tenant,
            user_id: user,
        },
        ws,
    )
}

fn fact(content: &str, author: &str, status: &str, key: Option<&str>) -> NewMemory {
    NewMemory {
        layer: "semantic".into(),
        content: content.into(),
        fact_key: key.map(str::to_string),
        status: status.into(),
        author: author.into(),
        ..Default::default()
    }
}

#[tokio::test]
async fn versions_contradictions_and_forgetting() {
    let db = fresh_db().await;
    let (scope, _) = seed(&db, Uuid::now_v7(), "a@example.org").await;
    let mut tx = db.scoped(scope).await.unwrap();

    // The agent infers a city; the user later states another one: the user's statement supersedes.
    let first = store::remember(
        &mut tx,
        scope,
        fact("Lives in Lyon", "agent", "inferred", Some("home_city")),
    )
    .await
    .unwrap();
    let Remembered::Created { item: lyon } = first else {
        panic!("{first:?}")
    };
    let second = store::remember(
        &mut tx,
        scope,
        fact("Lives in Paris", "user", "confirmed", Some("home_city")),
    )
    .await
    .unwrap();
    let Remembered::Superseded {
        item: paris,
        previous_id,
    } = second
    else {
        panic!("{second:?}")
    };
    assert_eq!(previous_id, lyon.id);
    assert_eq!(paris.version, 2);

    // The agent now infers Lyon again: less reliable than the user, so it is kept aside.
    let third = store::remember(
        &mut tx,
        scope,
        fact("Lives in Marseille", "agent", "inferred", Some("home_city")),
    )
    .await
    .unwrap();
    let Remembered::Conflict {
        item: marseille,
        existing_id,
    } = third
    else {
        panic!("{third:?}")
    };
    assert_eq!(existing_id, paris.id);
    let review = store::list(
        &mut tx,
        &ListFilter {
            needs_review: true,
            limit: 10,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(review.len(), 1);

    // Same text again: a duplicate, refreshed (and upgraded when the user confirms it).
    let dup = store::remember(&mut tx, scope, fact("lives in paris.", "agent", "inferred", None))
        .await
        .unwrap();
    assert!(matches!(dup, Remembered::Duplicate { .. }));
    let p = store::provenance(&mut tx, paris.id).await.unwrap();
    assert_eq!(p.versions.len(), 2);
    assert_eq!(p.item.mentions, 2);

    // The user keeps Marseille after all: Paris becomes history.
    let kept = store::resolve(&mut tx, marseille.id, true).await.unwrap();
    assert_eq!(kept.status, "confirmed");
    assert_eq!(kept.version, 3);
    assert!(
        store::get(&mut tx, paris.id)
            .await
            .unwrap()
            .superseded_at
            .is_some()
    );

    // A user edit creates a new version.
    let edited = store::update(
        &mut tx,
        scope,
        kept.id,
        MemoryPatch {
            content: Some("Lives in Marseille since 2024".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(edited.version, 4);
    assert_eq!(edited.fact_key.as_deref(), Some("home_city"));

    // Forgetting removes every version and is not undone by the agent re-learning it.
    let f = forget::forget_item(&mut tx, edited.id).await.unwrap();
    assert_eq!(f.items, 4);
    let again = store::remember(&mut tx, scope, fact("Lives in Lyon", "agent", "inferred", None))
        .await
        .unwrap();
    assert!(matches!(again, Remembered::Forgotten));
    // The user can still add it back explicitly.
    let back = store::remember(&mut tx, scope, fact("Lives in Lyon", "user", "confirmed", None))
        .await
        .unwrap();
    assert!(matches!(back, Remembered::Created { .. }));

    // Secrets are refused; private mode stops learning.
    let err = store::remember(
        &mut tx,
        scope,
        fact("API key: sk-live-abcdefghijklmnopqrst", "user", "confirmed", None),
    )
    .await
    .unwrap_err();
    assert_eq!(err.fields[0].code, "contains_secret");
    store::set_private_mode(&mut tx, true).await.unwrap();
    let private = store::remember(&mut tx, scope, fact("Likes jazz", "agent", "inferred", None))
        .await
        .unwrap();
    assert!(matches!(private, Remembered::Private));
    tx.commit().await.unwrap();
}

/// What a run learned by reading an import (ADR-0056) is not the person's own act: private mode
/// and forgotten items apply. The person's own export, imported as is, still always goes in.
#[tokio::test]
async fn what_a_run_reads_in_an_import_obeys_private_mode_and_forgotten_items() {
    let db = fresh_db().await;
    let (scope, _) = seed(&db, Uuid::now_v7(), "read@example.org").await;
    let read = |content: &str| NewMemory {
        run_id: Some(Uuid::now_v7()),
        ..fact(content, "import", "inferred", None)
    };
    let mut tx = db.scoped(scope).await.unwrap();

    let forgotten = store::remember(&mut tx, scope, fact("Plays the cello", "user", "confirmed", None))
        .await
        .unwrap();
    forget::forget_item(&mut tx, forgotten.item().unwrap().id)
        .await
        .unwrap();
    let again = store::remember(&mut tx, scope, read("Plays the cello"))
        .await
        .unwrap();
    assert!(matches!(again, Remembered::Forgotten), "{again:?}");

    store::set_private_mode(&mut tx, true).await.unwrap();
    let private = store::remember(&mut tx, scope, read("Likes long walks"))
        .await
        .unwrap();
    assert!(matches!(private, Remembered::Private), "{private:?}");
    // The person's own export goes in whatever the mode.
    let own = store::remember(
        &mut tx,
        scope,
        fact("Likes long walks", "import", "confirmed", None),
    )
    .await
    .unwrap();
    assert!(matches!(own, Remembered::Created { .. }), "{own:?}");
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn ingestion_hybrid_search_isolation_and_cascade() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let (ada, _) = seed(&db, tenant, "ada@example.org").await;
    let (bob, _) = seed(&db, tenant, "bob@example.org").await;
    let embedder = HashEmbedder::new(Mode::Test).unwrap();

    let mut tx = db.scoped(ada).await.unwrap();
    let doc = "# Garden plan\n\n## Tomatoes\n\nPlant the tomatoes in April along the south fence.\n\n\
               ## Roses\n\nPrune the roses in February.\n";
    let added = ingest::add(
        &mut tx,
        ada,
        ingest::NewSource {
            workspace_id: None,
            context_id: None,
            kind: "document".into(),
            title: None,
            origin: Some("garden.md".into()),
            mime: "text/markdown".into(),
            bytes: doc.as_bytes().to_vec(),
            shared: false,
            knowledge: false,
        },
    )
    .await
    .unwrap();
    let source = added.source().clone();
    assert_eq!(source.status, "pending");
    let (kind, raw) = ingest::raw(&mut tx, source.id).await.unwrap();
    assert_eq!(kind, Kind::Markdown);
    let indexed = ingest::index(&mut tx, ada, source.id, extract(kind, &raw))
        .await
        .unwrap();
    assert_eq!(indexed.status, "indexed");
    assert_eq!(indexed.chunks, 2);
    // Same bytes again: nothing new.
    let again = ingest::add(
        &mut tx,
        ada,
        ingest::NewSource {
            workspace_id: None,
            context_id: None,
            kind: "document".into(),
            title: None,
            origin: Some("garden.md".into()),
            mime: "text/markdown".into(),
            bytes: doc.as_bytes().to_vec(),
            shared: false,
            knowledge: false,
        },
    )
    .await
    .unwrap();
    assert!(matches!(again, ingest::Added::Unchanged { .. }));

    let derived = store::remember(
        &mut tx,
        ada,
        NewMemory {
            source_id: Some(source.id),
            ..fact(
                "The tomatoes go along the south fence",
                "document",
                "inferred",
                None,
            )
        },
    )
    .await
    .unwrap();
    store::remember(
        &mut tx,
        ada,
        fact("Ada's favourite flower is the rose", "user", "confirmed", None),
    )
    .await
    .unwrap();
    assert_eq!(embed_pending(&mut tx, &embedder, 100).await.unwrap(), 4);
    // Nothing left to embed; identical content reuses vectors.
    assert_eq!(embed_pending(&mut tx, &embedder, 100).await.unwrap(), 0);

    for strategy in [Strategy::Lexical, Strategy::Vector, Strategy::Hybrid] {
        let q = Query {
            strategy,
            ..Query::new("when should I plant tomatoes?", "en")
        };
        let hits = search::search(&mut tx, Some(&embedder), &q).await.unwrap();
        assert!(!hits.is_empty(), "{strategy:?}");
        let chunk = hits.iter().find(|h| h.kind == HitKind::Chunk).expect("a chunk");
        assert!(chunk.content.contains("April"), "{strategy:?}: {hits:?}");
        assert_eq!(chunk.citation.source_title.as_deref(), Some("garden.md"));
        assert_eq!(chunk.citation.heading.as_deref(), Some("Garden plan > Tomatoes"));
    }
    // French question, English text: exact words still match.
    let hits = search::search(&mut tx, None, &Query::new("tomatoes avril?", "fr"))
        .await
        .unwrap();
    assert!(hits.iter().any(|h| h.content.contains("tomatoes")));
    tx.commit().await.unwrap();

    // Bob sees none of it, lexically or by vectors.
    let mut tx = db.scoped(bob).await.unwrap();
    for strategy in [Strategy::Lexical, Strategy::Vector, Strategy::Hybrid] {
        let q = Query {
            strategy,
            ..Query::new("tomatoes roses garden", "en")
        };
        assert!(
            search::search(&mut tx, Some(&embedder), &q)
                .await
                .unwrap()
                .is_empty()
        );
    }
    assert!(
        graph::graph(&mut tx, &GraphQuery::default())
            .await
            .unwrap()
            .nodes
            .is_empty()
    );
    tx.commit().await.unwrap();

    // Forgetting the document removes its chunks, vectors and what was learned from it.
    let mut tx = db.scoped(ada).await.unwrap();
    let f = forget::forget_source(&mut tx, source.id).await.unwrap();
    assert_eq!((f.sources, f.chunks, f.items), (1, 2, 1));
    assert!(store::get(&mut tx, derived.item().unwrap().id).await.is_err());
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM embeddings WHERE target_kind = 'chunk'")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(left, 0);
    let hits = search::search(&mut tx, Some(&embedder), &Query::new("tomatoes", "en"))
        .await
        .unwrap();
    assert!(hits.iter().all(|h| !h.content.contains("tomatoes")));
    tx.commit().await.unwrap();
}

async fn message(db: &Db, scope: Scope, ws: Uuid, conversation: Option<Uuid>, text: &str) -> (Uuid, Uuid) {
    let pool = db.system();
    let conv = match conversation {
        Some(c) => c,
        None => {
            let c = Uuid::now_v7();
            let agent: Uuid = sqlx::query_scalar("SELECT id FROM agents WHERE owner_user_id = $1")
                .bind(scope.user_id)
                .fetch_one(pool)
                .await
                .unwrap();
            sqlx::query(
                "INSERT INTO conversations (id, tenant_id, workspace_id, user_id, agent_id) VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(c)
            .bind(scope.tenant_id)
            .bind(ws)
            .bind(scope.user_id)
            .bind(agent)
            .execute(pool)
            .await
            .unwrap();
            c
        }
    };
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO messages (id, tenant_id, conversation_id, user_id, role, content) VALUES ($1, $2, $3, $4, 'user', $5)",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(conv)
    .bind(scope.user_id)
    .bind(text)
    .execute(pool)
    .await
    .unwrap();
    (conv, id)
}

/// Makes the previous messages look old, so routing does not treat the next one as a follow-up.
async fn age_messages(db: &Db) {
    sqlx::query("UPDATE messages SET created_at = created_at - interval '2 hours'")
        .execute(db.system())
        .await
        .unwrap();
}

/// A document that is not a message (an imported one, ADR-0056) is routed by the same rules: a
/// context it names, else similarity, else a new context named after the document.
#[tokio::test]
async fn a_document_is_routed_to_the_context_it_belongs_to() {
    let db = fresh_db().await;
    let (scope, ws) = seed(&db, Uuid::now_v7(), "doc@example.org").await;
    let embedder = HashEmbedder::new(Mode::Test).unwrap();
    let mut tx = db.scoped(scope).await.unwrap();
    let kitchen = contexts::create(
        &mut tx,
        scope,
        ws,
        "Kitchen renovation",
        "topic",
        "english",
        "user",
    )
    .await
    .unwrap();

    let named = router::route_text(
        &mut tx,
        scope,
        Some(&embedder),
        ws,
        "tiles.md",
        "Notes for the kitchen renovation: tiles from the shop on Main Street.",
    )
    .await
    .unwrap();
    assert_eq!(
        (named.context_id, named.decision),
        (kitchen.id, Decision::Mention)
    );
    assert!(!named.created);

    let other = router::route_text(
        &mut tx,
        scope,
        Some(&embedder),
        ws,
        "Garden plans",
        "Plant tomatoes and basil in April along the south fence.",
    )
    .await
    .unwrap();
    assert!(other.created);
    assert_eq!(other.title, "Garden plans");
    let events: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM context_events WHERE kind = 'document_routed' AND context_id = ANY($1)",
    )
    .bind(vec![kitchen.id, other.context_id])
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(events, 2);
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn routing_merge_and_split() {
    let db = fresh_db().await;
    let (scope, ws) = seed(&db, Uuid::now_v7(), "r@example.org").await;
    let embedder = HashEmbedder::new(Mode::Test).unwrap();
    let route = |conv: Uuid, msg: Uuid, text: &str| RouteInput {
        message_id: msg,
        conversation_id: conv,
        text: text.into(),
        explicit_context: None,
        consequential: false,
        ..Default::default()
    };

    let (conv, m1) = message(
        &db,
        scope,
        ws,
        None,
        "Let's plan the kitchen renovation: new tiles and a sink",
    )
    .await;
    let mut tx = db.scoped(scope).await.unwrap();
    let r1 = router::route(
        &mut tx,
        scope,
        Some(&embedder),
        None,
        &route(
            conv,
            m1,
            "Let's plan the kitchen renovation: new tiles and a sink",
        ),
    )
    .await
    .unwrap();
    assert!(r1.created);
    assert_eq!(r1.decision, Decision::New);
    embed_pending(&mut tx, &embedder, 50).await.unwrap();
    tx.commit().await.unwrap();

    // A short question right after looks like nothing else: it stays with what was just said.
    let (_, m2) = message(&db, scope, ws, Some(conv), "and the oven?").await;
    let mut tx = db.scoped(scope).await.unwrap();
    let r2 = router::route(
        &mut tx,
        scope,
        Some(&embedder),
        None,
        &route(conv, m2, "and the oven?"),
    )
    .await
    .unwrap();
    assert_eq!((r2.context_id, r2.decision), (r1.context_id, Decision::Recent));
    tx.commit().await.unwrap();

    // Hours later, an unrelated topic opens a new context.
    age_messages(&db).await;
    let text = "Book flights to Lisbon for the conference in May";
    let (_, m3) = message(&db, scope, ws, Some(conv), text).await;
    let mut tx = db.scoped(scope).await.unwrap();
    let r3 = router::route(&mut tx, scope, Some(&embedder), None, &route(conv, m3, text))
        .await
        .unwrap();
    assert!(r3.created, "{r3:?}");
    embed_pending(&mut tx, &embedder, 50).await.unwrap();
    tx.commit().await.unwrap();

    // Back to the kitchen later: attached to the kitchen context by similarity.
    age_messages(&db).await;
    let text = "Which tiles did we choose for the kitchen renovation?";
    let (_, m4) = message(&db, scope, ws, Some(conv), text).await;
    let mut tx = db.scoped(scope).await.unwrap();
    let r4 = router::route(&mut tx, scope, Some(&embedder), None, &route(conv, m4, text))
        .await
        .unwrap();
    assert_eq!(r4.context_id, r1.context_id, "{r4:?}");
    assert!(
        matches!(r4.decision, Decision::Similar | Decision::Mention),
        "{r4:?}"
    );
    // Mention by tag wins over everything else.
    let lisbon = contexts::get(&mut tx, r3.context_id).await.unwrap();
    let tag = format!(
        "#{} what about hotels?",
        lisbon.title.to_lowercase().replace(' ', "-")
    );
    tx.commit().await.unwrap();
    let (_, m5) = message(&db, scope, ws, Some(conv), &tag).await;
    let mut tx = db.scoped(scope).await.unwrap();
    let r5 = router::route(&mut tx, scope, None, None, &route(conv, m5, &tag))
        .await
        .unwrap();
    assert_eq!((r5.context_id, r5.decision), (r3.context_id, Decision::Mention));

    // Split the oven question out, then merge it back; history is recorded.
    let oven = contexts::split(&mut tx, scope, r1.context_id, &[m2], "Oven")
        .await
        .unwrap();
    assert_eq!(oven.message_count, 1);
    let merged = contexts::merge(&mut tx, scope, oven.id, r1.context_id)
        .await
        .unwrap();
    assert_eq!(merged.message_count, 3);
    let events = contexts::events(&mut tx, r1.context_id, 20).await.unwrap();
    let kinds: Vec<&str> = events.iter().map(|e| e.kind.as_str()).collect();
    assert!(
        kinds.contains(&"merged") && kinds.contains(&"split") && kinds.contains(&"routed"),
        "{kinds:?}"
    );
    // Forgetting a message rebuilds the context's words.
    forget::forget_message(&mut tx, m4).await.unwrap();
    let kw: String = sqlx::query_scalar("SELECT keywords FROM contexts WHERE id = $1")
        .bind(r1.context_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert!(!kw.contains("choose"));
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn people_graph_and_export_import() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let (ada, _) = seed(&db, tenant, "p@example.org").await;
    let (eve, _) = seed(&db, tenant, "e@example.org").await;

    let mut tx = db.scoped(ada).await.unwrap();
    let anna = people::create(
        &mut tx,
        ada,
        "Anna Moreau",
        people::PersonFields {
            relationship: Some(Some("sister".into())),
            birthday: Some(Some((12, 3, Some(1990)))),
            ..Default::default()
        },
        "user",
    )
    .await
    .unwrap();
    assert!(anna.age.is_some());
    assert_eq!(anna.row.field_status["birthday"], "confirmed");
    // The agent cannot override a confirmed field.
    let after = people::apply(
        &mut tx,
        anna.row.entity_id,
        people::PersonFields {
            relationship: Some(Some("cousin".into())),
            ..Default::default()
        },
        "agent",
    )
    .await
    .unwrap();
    assert_eq!(after.row.relationship.as_deref(), Some("sister"));

    store::remember(
        &mut tx,
        ada,
        NewMemory {
            about: vec![
                EntityRef {
                    name: "Anna Moreau".into(),
                    kind: "person".into(),
                },
                EntityRef {
                    name: "Lyon".into(),
                    kind: "place".into(),
                },
            ],
            ..fact("Anna moved to Lyon", "user", "confirmed", None)
        },
    )
    .await
    .unwrap();
    // A second card for the same person is suggested as a duplicate, never merged silently.
    let annie = people::create(
        &mut tx,
        ada,
        "Anna Moreaux",
        people::PersonFields::default(),
        "agent",
    )
    .await
    .unwrap();
    let dups = people::duplicates(&mut tx).await.unwrap();
    assert_eq!(dups.len(), 1);
    let merged = people::merge(&mut tx, anna.row.entity_id, annie.row.entity_id)
        .await
        .unwrap();
    assert!(merged.row.aliases.contains(&"Anna Moreaux".to_string()));

    // Her own card is one of them, one at most, and what is merged into another card keeps saying it.
    let own = |is_self| people::PersonFields {
        is_self: Some(is_self),
        ..Default::default()
    };
    let (me, made) = people::myself(&mut tx, ada, people::PersonFields::default(), "agent")
        .await
        .unwrap();
    assert!(made && me.row.is_self);
    let (again, made) = people::myself(&mut tx, ada, people::PersonFields::default(), "agent")
        .await
        .unwrap();
    assert!(!made && again.row.entity_id == me.row.entity_id);
    // Another card that is not hers changes nothing to it; the assistant cannot say whose a card is.
    people::apply(&mut tx, anna.row.entity_id, own(false), "user")
        .await
        .unwrap();
    people::apply(&mut tx, anna.row.entity_id, own(true), "agent")
        .await
        .unwrap();
    assert!(people::get(&mut tx, me.row.entity_id).await.unwrap().row.is_self);
    let ada_b = people::create(&mut tx, ada, "Ada B.", own(true), "user")
        .await
        .unwrap();
    assert!(ada_b.row.is_self);
    assert!(!people::get(&mut tx, me.row.entity_id).await.unwrap().row.is_self);
    let kept = people::merge(&mut tx, me.row.entity_id, ada_b.row.entity_id)
        .await
        .unwrap();
    assert!(kept.row.is_self);
    assert_eq!(
        people::list(&mut tx, None, 10).await.unwrap()[0].row.entity_id,
        me.row.entity_id
    );

    let g = graph::graph(
        &mut tx,
        &GraphQuery {
            center: Some(anna.row.entity_id),
            depth: 1,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(g.nodes.iter().any(|n| n.label == "Lyon"));
    assert!(g.edges.iter().any(|e| e.kind == "mentioned_with"));

    let dump = export::export(&mut tx).await.unwrap();
    assert_eq!(dump.people.len(), 2);
    assert_eq!(dump.people.iter().filter(|p| p.is_self).count(), 1);
    tx.commit().await.unwrap();

    let json = serde_json::to_string(&dump).unwrap();
    let parsed: export::Export = serde_json::from_str(&json).unwrap();
    let mut tx = db.scoped(eve).await.unwrap();
    let report = export::import(&mut tx, eve, parsed.clone()).await.unwrap();
    assert_eq!(report.items, 1);
    let again = export::import(&mut tx, eve, parsed).await.unwrap();
    assert_eq!((again.items, again.duplicates), (0, 1));
    let list = people::list(&mut tx, Some("anna"), 10).await.unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].row.birth_month, Some(3));
    tx.commit().await.unwrap();
}

/// An embedding service that does not answer.
struct Down;

impl bragnan_memory::embed::Embedder for Down {
    fn model(&self) -> &str {
        "provider:multilingual-e5-small"
    }
    fn dim(&self) -> usize {
        384
    }
    fn local(&self) -> bool {
        false
    }
    fn embed<'a>(
        &'a self,
        _: Vec<String>,
        _: bragnan_memory::embed::EmbedKind,
    ) -> bragnan_providers::BoxFuture<'a, Result<Vec<Vec<f32>>, bragnan_core::error::Error>> {
        Box::pin(async {
            Err(bragnan_core::error::Error::new(
                bragnan_core::error::ErrorKind::Unavailable,
                "the embedding service is down",
            ))
        })
    }
}

#[tokio::test]
async fn the_graph_links_a_topic_to_what_is_filed_under_it() {
    let db = fresh_db().await;
    let (ada, ws) = seed(&db, Uuid::now_v7(), "topics@example.org").await;
    let mut tx = db.scoped(ada).await.unwrap();
    let trip = contexts::create(&mut tx, ada, ws, "Trip to Lisbon", "topic", "english", "user")
        .await
        .unwrap();
    contexts::create(&mut tx, ada, ws, "Garden", "topic", "english", "user")
        .await
        .unwrap();
    for (text, key) in [("Sam comes to Lisbon", "a"), ("Sam keeps the tickets", "b")] {
        let memory = NewMemory {
            about: vec![EntityRef {
                name: "Sam".into(),
                kind: "person".into(),
            }],
            context_id: Some(trip.id),
            ..fact(text, "user", "confirmed", Some(key))
        };
        store::remember(&mut tx, ada, memory).await.unwrap();
    }
    let g = graph::graph(&mut tx, &GraphQuery::default()).await.unwrap();
    let sam = g.nodes.iter().find(|n| n.label == "Sam").unwrap();
    let links: Vec<_> = g.edges.iter().filter(|e| e.kind == "in_context").collect();
    // One link for both memories, heavier; nothing to a topic that has none.
    assert_eq!(links.len(), 1);
    assert_eq!(
        (links[0].from, links[0].to, links[0].weight),
        (sam.id, trip.id, 2)
    );
}

#[tokio::test]
async fn routing_by_words_while_the_embedder_is_down() {
    // Words are judged with the thresholds of words, not those of the model that did not answer:
    // otherwise every message opened a topic of its own.
    let db = fresh_db().await;
    let (scope, ws) = seed(&db, Uuid::now_v7(), "down@example.org").await;
    let route = |conv: Uuid, msg: Uuid, text: &str| RouteInput {
        message_id: msg,
        conversation_id: conv,
        text: text.into(),
        explicit_context: None,
        consequential: false,
        ..Default::default()
    };
    let first = "Let's plan the kitchen renovation: new tiles and a sink";
    let (conv, m1) = message(&db, scope, ws, None, first).await;
    let mut tx = db.scoped(scope).await.unwrap();
    let r1 = router::route(&mut tx, scope, Some(&Down), None, &route(conv, m1, first))
        .await
        .unwrap();
    assert!(r1.created);
    tx.commit().await.unwrap();

    age_messages(&db).await;
    let back = "Which tiles did we choose for the kitchen?";
    let (_, m2) = message(&db, scope, ws, Some(conv), back).await;
    let mut tx = db.scoped(scope).await.unwrap();
    let r2 = router::route(&mut tx, scope, Some(&Down), None, &route(conv, m2, back))
        .await
        .unwrap();
    assert_eq!((r2.context_id, r2.created), (r1.context_id, false), "{r2:?}");
    tx.commit().await.unwrap();
}

/// An arbiter that answers as scripted and remembers what it was shown.
struct Scripted {
    answer: fn(&[router::Contender]) -> Option<router::Verdict>,
    shown: std::sync::Mutex<Vec<Vec<String>>>,
}

impl router::Arbiter for Scripted {
    fn arbitrate<'a>(
        &'a self,
        question: &'a router::Question,
    ) -> bragnan_providers::BoxFuture<'a, Option<router::Verdict>> {
        let contenders = &question.contenders;
        self.shown
            .lock()
            .unwrap()
            .push(contenders.iter().map(|c| c.title.clone()).collect());
        Box::pin(async move { (self.answer)(contenders) })
    }
}

/// A person with two topics that a message about tiles matches equally.
async fn two_tile_topics(db: &Db, email: &str) -> (Scope, Uuid, Uuid, Uuid) {
    let (scope, ws) = seed(db, Uuid::now_v7(), email).await;
    let mut tx = db.scoped(scope).await.unwrap();
    let mut ids = Vec::new();
    for title in ["Kitchen tiles", "Bathroom tiles"] {
        let c = contexts::create(&mut tx, scope, ws, title, "topic", "english", "system")
            .await
            .unwrap();
        ids.push(c.id);
    }
    tx.commit().await.unwrap();
    (scope, ws, ids[0], ids[1])
}

async fn route_with(db: &Db, scope: Scope, ws: Uuid, arbiter: &Scripted, text: &str) -> router::Routed {
    let (conv, m) = message(db, scope, ws, None, text).await;
    let mut tx = db.scoped(scope).await.unwrap();
    let input = RouteInput {
        message_id: m,
        conversation_id: conv,
        text: text.into(),
        explicit_context: None,
        consequential: false,
        ..Default::default()
    };
    let r = router::route(&mut tx, scope, None, Some(arbiter), &input)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    r
}

#[tokio::test]
async fn the_arbiter_settles_what_the_scores_leave_open() {
    let db = fresh_db().await;
    let both = "Which tiles should we order this week?";

    // Both topics score the same: the arbiter is asked, and its choice is kept.
    let (scope, ws, kitchen, bathroom) = two_tile_topics(&db, "a1@example.org").await;
    let second = Scripted {
        answer: |c| c.get(1).map(|t| router::Verdict::Topic(t.id)),
        shown: Default::default(),
    };
    let r = route_with(&db, scope, ws, &second, both).await;
    let shown = second.shown.lock().unwrap().clone();
    assert_eq!(shown.len(), 1, "{r:?}");
    assert_eq!(shown[0].len(), 2, "{shown:?}");
    assert_eq!(
        (r.decision, r.created, r.ask),
        (Decision::Arbitrated, false, false),
        "{r:?}"
    );
    assert!([kitchen, bathroom].contains(&r.context_id));
    assert_eq!(r.title, shown[0][1]);

    // An answer outside what it was shown changes nothing.
    let (scope, ws, _, _) = two_tile_topics(&db, "a2@example.org").await;
    let stray = Scripted {
        answer: |_| Some(router::Verdict::Topic(Uuid::nil())),
        shown: Default::default(),
    };
    let r = route_with(&db, scope, ws, &stray, both).await;
    assert_eq!(stray.shown.lock().unwrap().len(), 1);
    assert_eq!(r.decision, Decision::Ambiguous, "{r:?}");

    // "New" opens a topic of its own.
    let (scope, ws, _, _) = two_tile_topics(&db, "a3@example.org").await;
    let fresh = Scripted {
        answer: |_| Some(router::Verdict::New),
        shown: Default::default(),
    };
    let r = route_with(&db, scope, ws, &fresh, both).await;
    assert_eq!((r.decision, r.created), (Decision::Arbitrated, true), "{r:?}");

    // A clear match is not a question.
    let (scope, ws, kitchen, _) = two_tile_topics(&db, "a4@example.org").await;
    let never = Scripted {
        answer: |_| Some(router::Verdict::New),
        shown: Default::default(),
    };
    let r = route_with(&db, scope, ws, &never, "The kitchen tiles for the kitchen wall").await;
    assert!(never.shown.lock().unwrap().is_empty(), "{r:?}");
    assert_eq!(r.context_id, kitchen);
}

/// Answers with the topic of this title, or a new one, and keeps what it was asked.
struct Says {
    title: Option<&'static str>,
    asked: std::sync::Mutex<Vec<router::Question>>,
}

impl Says {
    fn topic(title: Option<&'static str>) -> Self {
        Self {
            title,
            asked: std::sync::Mutex::default(),
        }
    }
    fn asked(&self) -> usize {
        self.asked.lock().unwrap().len()
    }
}

impl router::Arbiter for Says {
    fn arbitrate<'a>(
        &'a self,
        question: &'a router::Question,
    ) -> bragnan_providers::BoxFuture<'a, Option<router::Verdict>> {
        self.asked.lock().unwrap().push(question.clone());
        let verdict = match self.title {
            None => Some(router::Verdict::New),
            Some(title) => question
                .contenders
                .iter()
                .find(|c| c.title == title)
                .map(|c| router::Verdict::Topic(c.id)),
        };
        Box::pin(async move { verdict })
    }
}

#[tokio::test]
async fn a_request_leaves_the_open_card_for_what_it_is_about() {
    use bragnan_core::config::Filing;
    let db = fresh_db().await;
    let (scope, ws) = seed(&db, Uuid::now_v7(), "topics@example.org").await;
    let mut tx = db.scoped(scope).await.unwrap();
    let mut topic = async |title: &str| {
        contexts::create(&mut tx, scope, ws, title, "topic", "english", "user")
            .await
            .unwrap()
            .id
    };
    let (trip, car) = (topic("Holidays in Crete").await, topic("My car").await);
    tx.commit().await.unwrap();
    let (conv, first) = message(&db, scope, ws, None, "Find a hotel in Crete for July").await;
    let mut tx = db.scoped(scope).await.unwrap();
    contexts::attach_message(&mut tx, scope, first, trip, "system", serde_json::json!({}))
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let go = async |text: &str, arbiter: &Says, with: RouteInput| {
        let (_, id) = message(&db, scope, ws, Some(conv), text).await;
        let mut tx = db.scoped(scope).await.unwrap();
        let input = RouteInput {
            message_id: id,
            conversation_id: conv,
            text: text.into(),
            person: true,
            ..with
        };
        let r = router::route(&mut tx, scope, None, Some(arbiter), &input)
            .await
            .unwrap();
        // Nothing stays: each request starts from the same place.
        drop(tx);
        sqlx::query("DELETE FROM messages WHERE id = $1")
            .bind(id)
            .execute(db.system())
            .await
            .unwrap();
        r
    };
    let open = || RouteInput {
        near: Some(trip),
        ..Default::default()
    };

    // Six words, the card of the holidays open: it goes to the car, and says where it was.
    let says = Says::topic(Some("My car"));
    let r = go("Which tyres suit my car best?", &says, open()).await;
    assert_eq!(
        (r.context_id, r.decision, r.created),
        (car, Decision::Arbitrated, false)
    );
    assert_eq!(r.from.map(|f| f.title).as_deref(), Some("Holidays in Crete"));
    let asked = says.asked.lock().unwrap()[0].clone();
    assert_eq!(asked.current, Some(trip));
    assert_eq!(asked.contenders[0].recent, ["Find a hotel in Crete for July"]);

    // In another language, no word is shared with the topic: it is shown all the same, being a recent one.
    let french = "Quand faut-il changer les pneus ?"; // cspell:disable-line
    let r = go(french, &Says::topic(Some("My car")), open()).await;
    assert_eq!((r.context_id, r.decision), (car, Decision::Arbitrated));

    // No answer in time: a few words shared with another topic do not take the request away.
    let silent = Says::topic(Some("no such topic"));
    let r = go("Is there a car park?", &silent, open()).await;
    assert_eq!((r.context_id, r.from, silent.asked()), (trip, None, 1));

    // A subject nobody spoke of opens a topic; the same subject stays, and there is nothing to say.
    let r = go("Explain how a volcano is born", &Says::topic(None), open()).await;
    assert!(r.created && r.from.is_some(), "{r:?}");
    let r = go(
        "Compare the prices of three of them",
        &Says::topic(Some("Holidays in Crete")),
        open(),
    )
    .await;
    assert_eq!((r.context_id, r.from, r.proposed), (trip, None, None));
    assert!(!r.joined, "it was there already");
    // Nor when its card is not held: a button of the answer goes on in the conversation.
    let r = go(
        "I choose the hotel by the sea",
        &Says::topic(Some("Holidays in Crete")),
        RouteInput::default(),
    )
    .await;
    assert_eq!((r.context_id, r.from, r.joined), (trip, None, false));

    // Two words cannot be about something else: nobody is asked.
    let says = Says::topic(Some("My car"));
    let r = go("Go on", &says, open()).await;
    assert_eq!(
        (r.context_id, r.decision, says.asked()),
        (trip, Decision::Continuation, 0)
    );

    // "New topic" about one that exists joins it; about none, opens one. The open card is not a candidate
    // for that reason alone.
    let new = || RouteInput {
        asked_new: true,
        ..Default::default()
    };
    let says = Says::topic(Some("My car"));
    let r = go("Oil change for my car", &says, new()).await;
    assert_eq!((r.context_id, r.created, r.from), (car, false, None));
    assert!(r.joined, "it is told where it went");
    assert!(says.asked.lock().unwrap()[0].asked_new);
    assert!(
        go("Write a poem about autumn", &Says::topic(None), new())
            .await
            .created
    );

    // Proposed first: it stays, and the other topic is named.
    let propose = RouteInput {
        filing: Filing::Propose,
        ..open()
    };
    let r = go(
        "Which tyres suit my car best?",
        &Says::topic(Some("My car")),
        propose.clone(),
    )
    .await;
    assert_eq!((r.context_id, r.from), (trip, None));
    assert_eq!(r.proposed.unwrap().context_id, Some(car));
    let r = go("Explain how a volcano is born", &Says::topic(None), propose).await;
    assert_eq!((r.context_id, r.proposed.unwrap().context_id), (trip, None));

    // Off, and a pinned topic: nobody is asked either.
    let says = Says::topic(Some("My car"));
    let off = RouteInput {
        filing: Filing::Off,
        ..open()
    };
    let r = go("Which tyres suit my car best?", &says, off).await;
    assert_eq!((r.context_id, r.proposed, says.asked()), (trip, None, 0));
    sqlx::query("UPDATE contexts SET pinned = true WHERE id = $1")
        .bind(trip)
        .execute(db.system())
        .await
        .unwrap();
    let r = go("Which tyres suit my car best?", &says, open()).await;
    assert_eq!(
        (r.context_id, r.decision, says.asked()),
        (trip, Decision::Pinned, 0)
    );
    // The order the person gave comes first.
    let r = go(
        "Which tyres?",
        &says,
        RouteInput {
            explicit_context: Some(car),
            ..open()
        },
    )
    .await;
    assert_eq!((r.context_id, r.decision), (car, Decision::Explicit));
}

#[tokio::test]
async fn a_request_alone_goes_on_with_nothing_by_itself() {
    let db = fresh_db().await;
    let (scope, ws) = seed(&db, Uuid::now_v7(), "alone@example.org").await;
    let route = |conv: Uuid, id: Uuid, text: &str| RouteInput {
        message_id: id,
        conversation_id: conv,
        text: text.into(),
        person: true,
        ..Default::default()
    };
    let mut before = Vec::new();
    // Without a model to ask, two requests of their own are two topics, however close in time.
    for text in ["Find a hotel in Crete for July", "Which tyres suit a small car?"] {
        let (conv, id) = message(&db, scope, ws, None, text).await;
        let mut tx = db.scoped(scope).await.unwrap();
        let r = router::route(&mut tx, scope, None, None, &route(conv, id, text))
            .await
            .unwrap();
        tx.commit().await.unwrap();
        assert!(r.created, "{r:?}");
        before.push(r.context_id);
    }
    assert_ne!(before[0], before[1]);

    // The topic opened for one request goes when that request leaves it; one with something in it stays.
    let mut tx = db.scoped(scope).await.unwrap();
    assert!(!contexts::drop_if_empty(&mut tx, before[0]).await.unwrap());
    sqlx::query("UPDATE messages SET context_id = $2 WHERE context_id = $1")
        .bind(before[0])
        .bind(before[1])
        .execute(&mut *tx)
        .await
        .unwrap();
    assert!(contexts::drop_if_empty(&mut tx, before[0]).await.unwrap());
}

/// An embedding service that refuses one text, and every batch that holds it.
struct Picky(std::sync::atomic::AtomicUsize);

impl bragnan_memory::embed::Embedder for Picky {
    fn model(&self) -> &str {
        "provider:picky"
    }
    fn dim(&self) -> usize {
        384
    }
    fn local(&self) -> bool {
        false
    }
    fn embed<'a>(
        &'a self,
        texts: Vec<String>,
        _: bragnan_memory::embed::EmbedKind,
    ) -> bragnan_providers::BoxFuture<'a, Result<Vec<Vec<f32>>, bragnan_core::error::Error>> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Box::pin(async move {
            if texts.iter().any(|t| t.contains("poison")) {
                return Err(bragnan_core::error::Error::new(
                    bragnan_core::error::ErrorKind::Validation,
                    "input too long",
                ));
            }
            Ok(texts.iter().map(|_| vec![0.5; 384]).collect())
        })
    }
}

#[tokio::test]
async fn a_text_the_model_refuses_does_not_stop_the_others_and_is_said() {
    use bragnan_memory::embed::{Embedded, embed_some};
    let db = fresh_db().await;
    let (ada, _) = seed(&db, Uuid::now_v7(), "picky@example.org").await;
    let mut tx = db.scoped(ada).await.unwrap();
    for text in ["Ada likes roses", "poison", "Ada has a cat", "Ada swims"] {
        store::remember(&mut tx, ada, fact(text, "user", "confirmed", None))
            .await
            .unwrap();
    }
    let model = Picky(Default::default());
    let some = |written, refused| Embedded { written, refused };
    assert_eq!(embed_some(&mut tx, &model, 100).await.unwrap(), some(3, 1));
    // Only the refused one is left. Nothing works then: it is a failure, which whoever asks counts.
    assert!(embed_some(&mut tx, &model, 100).await.is_err());
    // A service that is down is not asked for each text.
    let asked = std::sync::atomic::AtomicUsize::new(0);
    let down = Picky(asked);
    sqlx::query("UPDATE memory_items SET content = 'poison ' || id")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("DELETE FROM embeddings")
        .execute(&mut *tx)
        .await
        .unwrap();
    assert!(embed_some(&mut tx, &down, 100).await.is_err());
    assert!(down.0.load(std::sync::atomic::Ordering::SeqCst) <= 4);
}

/// Two topics about cats, and what the person filed by hand: "What should Felix eat in winter?" is about Felix.
#[tokio::test]
async fn what_was_filed_by_hand_teaches_where_the_next_ones_go() {
    use bragnan_core::config::Filing;
    use bragnan_memory::corrections::{self, Refused};
    let db = fresh_db().await;
    let (scope, ws) = seed(&db, Uuid::now_v7(), "cats@example.org").await;
    let mut tx = db.scoped(scope).await.unwrap();
    let mut topic = async |title: &str| {
        contexts::create(&mut tx, scope, ws, title, "topic", "english", "user")
            .await
            .unwrap()
            .id
    };
    let (both, one) = (topic("The two cats").await, topic("Vet and food").await);
    tx.commit().await.unwrap();

    let corrected = async |text: &str, to: Uuid, no: Option<Refused>| {
        let (_, id) = message(&db, scope, ws, None, text).await;
        let mut tx = db.scoped(scope).await.unwrap();
        contexts::attach_message(&mut tx, scope, id, to, "user", serde_json::json!({}))
            .await
            .unwrap();
        corrections::learn(&mut tx, scope, id, to, no).await.unwrap();
        tx.commit().await.unwrap();
        id
    };
    let go = async |text: &str, arbiter: &Says, with: RouteInput| {
        let (conv, id) = message(&db, scope, ws, None, text).await;
        let mut tx = db.scoped(scope).await.unwrap();
        let input = RouteInput {
            message_id: id,
            conversation_id: conv,
            text: text.into(),
            person: true,
            ..with
        };
        let r = router::route(&mut tx, scope, None, Some(arbiter), &input)
            .await
            .unwrap();
        // Nothing stays: each request starts from the same place.
        drop(tx);
        sqlx::query("DELETE FROM messages WHERE id = $1")
            .bind(id)
            .execute(db.system())
            .await
            .unwrap();
        r
    };
    let taught = |near: Option<Uuid>| RouteInput {
        near,
        learn: true,
        ..Default::default()
    };
    let silent = || Says::topic(Some("no such topic"));
    let next = "What should Felix eat in summer?";

    let first = corrected(
        "What should Felix eat in winter?",
        one,
        Some(Refused::Topic(both)),
    )
    .await;

    // The arbiter is told, and its choice is kept.
    let says = Says::topic(Some("Vet and food"));
    let r = go(next, &says, taught(Some(both))).await;
    assert_eq!(
        (r.context_id, r.decision, r.learned),
        (one, Decision::Arbitrated, true)
    );
    let asked = says.asked.lock().unwrap()[0].clone();
    assert_eq!(asked.corrections.len(), 1);
    assert_eq!(asked.corrections[0].topic, one);
    assert_eq!(asked.corrections[0].refused, Some(Refused::Topic(both)));

    // It chooses the place the person refused for nearly the same words: it is proposed, not done.
    let r = go(next, &Says::topic(Some("The two cats")), taught(Some(one))).await;
    assert_eq!((r.context_id, r.from), (one, None));
    assert_eq!(r.proposed.unwrap().context_id, Some(both));
    // Turned off: as if nothing had been moved.
    let says = Says::topic(Some("The two cats"));
    let off = RouteInput {
        learn: false,
        ..taught(Some(one))
    };
    let r = go(next, &says, off).await;
    assert_eq!((r.context_id, r.proposed, r.learned), (both, None, false));
    assert!(says.asked.lock().unwrap()[0].corrections.is_empty());

    // Something else is not concerned.
    let says = Says::topic(Some("The two cats"));
    let r = go("Book a train to Lyon on Friday", &says, taught(Some(one))).await;
    assert_eq!((r.context_id, r.proposed), (both, None));
    assert!(says.asked.lock().unwrap()[0].corrections.is_empty());

    // The arbiter does not answer. One correction is only a hint; two that agree are a habit.
    let r = go(next, &silent(), taught(Some(both))).await;
    assert_eq!(r.context_id, both, "{r:?}");
    corrected("What should Felix eat in spring?", one, None).await;
    let r = go(next, &silent(), taught(Some(both))).await;
    assert_eq!(
        (r.context_id, r.decision, r.learned),
        (one, Decision::Learned, true)
    );
    // Where the person wants it only proposed, a habit is proposed too.
    let propose = RouteInput {
        filing: Filing::Propose,
        ..taught(Some(both))
    };
    let r = go(next, &silent(), propose).await;
    assert_eq!((r.context_id, r.proposed.unwrap().context_id), (both, Some(one)));

    // A second move of the same request replaces the first; the list says so, and one can be forgotten.
    let mut tx = db.scoped(scope).await.unwrap();
    corrections::learn(&mut tx, scope, first, both, Some(Refused::Topic(one)))
        .await
        .unwrap();
    let all = corrections::list(&mut tx).await.unwrap();
    assert_eq!(all.len(), 2);
    let again = all.iter().find(|c| c.context_id == both).unwrap();
    assert_eq!(again.request, "What should Felix eat in winter?");
    assert_eq!(again.refused_title, None, "they came back to it");
    assert_eq!(corrections::forget(&mut tx, Some(again.id)).await.unwrap(), 1);
    assert_eq!(corrections::list(&mut tx).await.unwrap().len(), 1);
    tx.commit().await.unwrap();

    // Someone else sees none of it, and forgets none of it.
    let (other, _) = seed(&db, Uuid::now_v7(), "other-cats@example.org").await;
    let mut tx = db.scoped(other).await.unwrap();
    assert!(corrections::list(&mut tx).await.unwrap().is_empty());
    assert_eq!(corrections::forget(&mut tx, None).await.unwrap(), 0);
    drop(tx);

    // Merged topics: a line drawn between them says nothing any more, the rest follows.
    corrected("What does the vet cost?", one, Some(Refused::Topic(both))).await;
    let mut tx = db.scoped(scope).await.unwrap();
    contexts::merge(&mut tx, scope, one, both).await.unwrap();
    let left = corrections::list(&mut tx).await.unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].context_id, both);
    assert_eq!(corrections::forget(&mut tx, None).await.unwrap(), 1);
}

/// What a reading taught is taken back: what it had replaced counts again, and a later correction stays.
#[tokio::test]
async fn what_was_learned_is_taken_back() {
    let db = fresh_db().await;
    let (scope, ws) = seed(&db, Uuid::now_v7(), "a@example.org").await;
    let since = time::OffsetDateTime::now_utc();
    let (talk, run) = (Uuid::now_v7(), Uuid::now_v7());
    for sql in [
        "INSERT INTO conversations (id, tenant_id, workspace_id, user_id, agent_id)
         SELECT $1, $3, $4, $5, a.id FROM agents a WHERE a.owner_user_id = $5 AND $2::uuid IS NOT NULL",
        "INSERT INTO runs (id, tenant_id, workspace_id, user_id, agent_id, conversation_id, trigger, status)
         SELECT $2, $3, $4, $5, a.id, $1, 'import', 'succeeded' FROM agents a WHERE a.owner_user_id = $5",
    ] {
        sqlx::query(sql)
            .bind(talk)
            .bind(run)
            .bind(scope.tenant_id)
            .bind(ws)
            .bind(scope.user_id)
            .execute(db.system())
            .await
            .unwrap();
    }
    let mut tx = db.scoped(scope).await.unwrap();
    let item = |r: Remembered| match r {
        Remembered::Created { item } | Remembered::Superseded { item, .. } => item.id,
        other => panic!("{other:?}"),
    };
    let mut say = async |content: &str, key: &str, run_id: Option<Uuid>| {
        let m = NewMemory {
            run_id,
            ..fact(content, "import", "inferred", Some(key))
        };
        item(store::remember(&mut tx, scope, m).await.unwrap())
    };
    let lyon = say("Lives in Lyon", "home_city", None).await;
    say("Lives in Paris", "home_city", Some(run)).await;
    let tea = say("Drinks tea", "drink", None).await;
    say("Drinks coffee", "drink", Some(run)).await;
    let milk = say("Drinks milk", "drink", None).await;
    let taken = forget::take_back(&mut tx, &[], Some(talk), since).await.unwrap();
    assert_eq!(taken.items, 2);
    let now: Vec<(Uuid, bool, Option<Uuid>)> = sqlx::query_as(
        "SELECT id, superseded_at IS NULL, previous_id FROM memory_items ORDER BY created_at, id",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(now.len(), 3);
    for expected in [(lyon, true, None), (tea, false, None), (milk, true, Some(tea))] {
        assert!(now.contains(&expected), "{expected:?} in {now:?}");
    }
    let tombstones: i64 = sqlx::query_scalar("SELECT count(*) FROM memory_tombstones")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(tombstones, 0, "it can be learned again");
}

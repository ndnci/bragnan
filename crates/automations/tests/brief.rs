#![allow(clippy::unwrap_used, clippy::expect_used)]
// What a person asks for in French. cspell:ignore météo
//! The morning brief against a real database: one for each person, asked at its time in their language with
//! what they ticked, changed only on its own screen, and quiet when the instance turned it off.

use std::sync::Mutex;

use bragnan_automations::brief::{self, Day, NewBrief, Source};
use bragnan_automations::engine::{self, RunStarter, StartFuture};
use bragnan_automations::{self as automations, Action, Definition, Trigger};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_notify::text::texts;
use serde_json::json;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

/// Keeps what it is asked, and starts nothing.
struct Listening {
    asked: Mutex<Vec<String>>,
    briefs: bool,
}

impl RunStarter for Listening {
    fn start<'a>(&'a self, _scope: Scope, text: String, _automation: (Uuid, Uuid)) -> StartFuture<'a> {
        self.asked.lock().unwrap().push(text);
        Box::pin(async { Err(Error::new(ErrorKind::Validation, "nothing is started here")) })
    }

    fn briefs(&self) -> bool {
        self.briefs
    }
}

async fn person(db: &Db, name: &str, locale: &str) -> Scope {
    let (tenant, user, ws) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let pool = db.system();
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, 't')")
        .bind(tenant)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO users (id, tenant_id, email, display_name, timezone, locale) VALUES ($1, $2, $3, $4, 'Europe/Paris', $5)",
    )
    .bind(user)
    .bind(tenant)
    .bind(format!("{name}@example.org"))
    .bind(name)
    .bind(locale)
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
    Scope {
        tenant_id: tenant,
        user_id: user,
    }
}

fn wanted(time: &str, reads: &[Source], words: Option<&str>) -> NewBrief {
    NewBrief {
        time: time.into(),
        days: Day::ALL.to_vec(),
        reads: reads.to_vec(),
        words: words.map(str::to_owned),
        past_limits: None,
        gathers: None,
        spaces: None,
        space_ids: None,
    }
}

async fn set(db: &Db, scope: Scope, b: &NewBrief) -> brief::Brief {
    let mut tx = db.scoped(scope).await.unwrap();
    let made = brief::set(&mut tx, b, false, OffsetDateTime::now_utc())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    made
}

/// Its time has come.
async fn due(db: &Db, id: Uuid) {
    sqlx::query("UPDATE automations SET next_run_at = $2 WHERE id = $1")
        .bind(id)
        .bind(OffsetDateTime::now_utc() - Duration::minutes(1))
        .execute(db.system())
        .await
        .unwrap();
}

#[tokio::test]
async fn it_asks_at_its_time_for_what_was_ticked_and_there_is_one_each() {
    let db = fresh_db().await;
    let (ada, bea) = (person(&db, "ada", "fr").await, person(&db, "bea", "en").await);
    let first = set(&db, ada, &wanted("07:30", &[Source::Tasks], None)).await;
    assert!(first.on && first.next_at.is_some() && first.timezone == "Europe/Paris");

    // Changed, it stays the same one; another person has none.
    let b = set(
        &db,
        ada,
        &wanted(
            "06:15",
            &[Source::Calendar, Source::Inbox],
            Some("La météo à Lyon"),
        ),
    )
    .await;
    assert_eq!((b.automation_id, b.time.as_str()), (first.automation_id, "06:15"));
    assert_eq!(b.reads, [Source::Calendar, Source::Inbox]);
    // Nobody is there to give it more: it goes on past the limits of a request, unless told otherwise. What is
    // not said stays as it was.
    assert!(b.past_limits);
    let mut stops = wanted("06:15", &b.reads, b.words.as_deref());
    stops.past_limits = Some(false);
    assert!(!set(&db, ada, &stops).await.past_limits);
    stops.past_limits = None;
    assert!(!set(&db, ada, &stops).await.past_limits);
    let mut tx = db.scoped(bea).await.unwrap();
    assert!(brief::get(&mut tx).await.unwrap().is_none());
    drop(tx);

    sqlx::query(
        "INSERT INTO notifications (id, tenant_id, user_id, kind, title, subject) VALUES
         ($1, $3, $4, 'automation.result', 'A price went down', '{}'),
         ($2, $3, $4, 'automation.result', 'The brief of yesterday', jsonb_build_object('kind', 'automation', 'id', $5::text))",
    )
    .bind(Uuid::now_v7())
    .bind(Uuid::now_v7())
    .bind(ada.tenant_id)
    .bind(ada.user_id)
    .bind(b.automation_id.to_string())
    .execute(db.system())
    .await
    .unwrap();

    due(&db, b.automation_id).await;
    let here = Listening {
        asked: Mutex::default(),
        briefs: true,
    };
    engine::tick(&db, &here).await.unwrap();
    let asked = here.asked.lock().unwrap().join("\n");
    let french = &texts("fr").brief;
    assert!(
        asked.contains(french.calendar) && asked.contains("La météo à Lyon"),
        "{asked}"
    );
    assert!(!asked.contains(french.tasks), "not ticked any more: {asked}");
    assert!(asked.contains("A price went down") && !asked.contains("The brief of yesterday"));
}

#[tokio::test]
async fn it_waits_while_the_instance_has_none_and_only_its_screen_changes_it() {
    let db = fresh_db().await;
    let ada = person(&db, "ada", "en").await;
    let b = set(&db, ada, &wanted("07:30", &Source::ALL, None)).await;
    due(&db, b.automation_id).await;
    let off = Listening {
        asked: Mutex::default(),
        briefs: false,
    };
    engine::tick(&db, &off).await.unwrap();
    assert!(off.asked.lock().unwrap().is_empty());
    let mut tx = db.scoped(ada).await.unwrap();
    let history = automations::runs(&mut tx, b.automation_id, 10).await.unwrap();
    assert_eq!(history[0].error_code.as_deref(), Some("feature_off"));

    let sentence = Definition {
        name: "Mine".into(),
        description: None,
        goal: None,
        workspace_id: None,
        trigger: Trigger::Manual,
        schedule_kind: None,
        schedule: None,
        timezone: None,
        starts_at: None,
        ends_at: None,
        run_at: None,
        event_kind: None,
        event_filter: None,
        action: Action::AgentRun,
        action_config: json!({ "prompt": "Something else" }),
        concurrency: Default::default(),
        catch_up: Default::default(),
        max_attempts: None,
        monthly_budget_micros: None,
    };
    let now = OffsetDateTime::now_utc();
    assert!(
        automations::update(&mut tx, b.automation_id, &sentence, now)
            .await
            .is_err()
    );
    // Paused, saving it again turns it on; removed, there is none.
    automations::set_paused(&mut tx, b.automation_id, true, now)
        .await
        .unwrap();
    assert!(!brief::get(&mut tx).await.unwrap().unwrap().on);
    let again = brief::set(&mut tx, &wanted("08:00", &Source::ALL, None), false, now)
        .await
        .unwrap();
    assert!(again.on && again.next_at.is_some());
    brief::remove(&mut tx).await.unwrap();
    assert!(brief::get(&mut tx).await.unwrap().is_none());
}

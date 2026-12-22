//! Robots that learn by trying, in a simulation (ADR-0114, level 3).
//!
//! The program is Bragnan's (`kits/training/robot.py`), like the one of tables: it runs step by step in a
//! workshop named by the robot, with the simulation kit and without network. What comes back is a report, one
//! try as a scene an answer plays back (ADR-0112), and the table of numbers the robot learned.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::ids::new_id;
use bragnan_db::{Db, Scope, Tx, db_err, sqlx};
use bragnan_files as files;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::types::Json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::training::{self, Better, Desk, Ended, Missing, Program, Status};
use crate::workshops::Opened;

/// One step of what a robot learns.
pub const STEP_KIND: &str = "robot.step";
const SOURCE: &str = include_str!("../../../kits/training/robot.py");
pub const KIT: &str = "simulation";
const MAX_REPORT: u64 = 1024 * 1024;
/// How long a robot may try, in minutes: a first look, the usual, a long one.
pub const MINUTES: [i32; 3] = [5, 15, 45];

const PROGRAM: Program = Program {
    file: "robot.py",
    kit: KIT,
    status: "SELECT status FROM robots WHERE id = $1",
};

/// What a robot learns to do: each one is a world of Gymnasium.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
#[schema(as = RobotTask)]
pub enum Task {
    /// A cart keeps a pole upright.
    Balance,
    /// Three links swim.
    Swim,
    /// Two legs and a long body run.
    Run,
    /// One leg hops.
    Hop,
    /// Two legs walk.
    Walk,
}

impl Task {
    pub const ALL: [Self; 5] = [Self::Balance, Self::Swim, Self::Run, Self::Hop, Self::Walk];
}

/// The middle one of several tries.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = RobotTries)]
pub struct Tries {
    /// How far it went.
    pub metres: f64,
    /// How long it lasted.
    pub seconds: f64,
    /// How many ended with a fall.
    pub fell: u32,
}

/// Whether it does as well in worlds that are a little different.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = RobotHolds)]
pub enum Holds {
    Yes,
    Partly,
    No,
}

/// What counts for this task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = RobotScore)]
pub enum Score {
    Metres,
    Seconds,
}

/// What was measured, in tries the robot never made. Read from the program's file: anything else in it is
/// dropped.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = RobotReport)]
pub struct Report {
    pub score: Score,
    /// How many times it tried, to learn.
    pub tries: u64,
    pub learned_seconds: u64,
    /// How many tries each measure is made of.
    pub measured: u32,
    /// The longest a try may last, in seconds.
    pub longest: f64,
    /// The same robot doing nothing.
    pub nothing: Tries,
    pub trained: Tries,
    /// In worlds with other masses, friction and joints.
    pub changed: Tries,
    /// Better than doing nothing.
    pub better: Better,
    pub holds: Holds,
}

#[derive(Debug, Clone, PartialEq, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct Robot {
    pub id: Uuid,
    pub name: String,
    pub task: Task,
    pub minutes: i32,
    /// It also learns in worlds that are a little different.
    pub varied: bool,
    pub status: Status,
    /// Steps done, of how many.
    pub part: i32,
    pub parts: i32,
    /// Seconds of learning, and how well it did then.
    #[schema(value_type = Vec<Vec<f64>>)]
    pub curve: Json<Vec<(f64, f64)>>,
    #[schema(value_type = Option<Report>)]
    pub report: Option<Json<Report>>,
    /// One of its tries, a scene in Files.
    pub scene_file_id: Option<Uuid>,
    /// What it learned, a table of numbers in Files.
    pub policy_file_id: Option<Uuid>,
    /// Why it failed (a code).
    pub error: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub finished_at: Option<OffsetDateTime>,
}

/// A file in the trash is no longer there, until it is taken out of it.
const ROBOT: &str = "SELECT id, name, task, minutes, varied, status, part, parts, curve, report, error,
    created_at, finished_at,
    (SELECT f.id FROM files f WHERE f.id = robots.scene_file_id AND f.deleted_at IS NULL) AS scene_file_id,
    (SELECT f.id FROM files f WHERE f.id = robots.policy_file_id AND f.deleted_at IS NULL) AS policy_file_id
    FROM robots";

#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
#[schema(as = NewRobot)]
pub struct New {
    pub name: String,
    pub task: Task,
    /// 5, 15 (the usual) or 45.
    #[serde(default)]
    pub minutes: Option<i32>,
    #[serde(default)]
    pub varied: bool,
}

/// The folder of the kit, or what is missing. `workshop`: the feature is on.
pub async fn kit(db: &Db, workshop: bool) -> Result<Result<String, Missing>, Error> {
    training::kit_of(db, workshop, KIT, |_| true).await
}

pub async fn list(tx: &mut Tx) -> Result<Vec<Robot>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{ROBOT} ORDER BY created_at DESC, id LIMIT 200"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

async fn find(tx: &mut Tx, id: Uuid) -> Result<Option<Robot>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{ROBOT} WHERE id = $1")))
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<Robot, Error> {
    find(tx, id).await?.ok_or_else(Error::not_found)
}

pub async fn start(db: &Db, scope: Scope, new: &New) -> Result<Robot, Error> {
    let name = training::a_name(&new.name)?;
    let minutes = new.minutes.unwrap_or(MINUTES[1]);
    if !MINUTES.contains(&minutes) {
        return Err(Error::field("minutes", "invalid"));
    }
    let id = new_id();
    let mut tx = db.scoped(scope).await?;
    // The index refuses a second one at the same time.
    let added = sqlx::query(
        "INSERT INTO robots (id, tenant_id, user_id, name, task, minutes, varied)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         ON CONFLICT (user_id) WHERE status IN ('queued', 'training') DO NOTHING",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(name)
    .bind(new.task)
    .bind(minutes)
    .bind(new.varied)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    if added.rows_affected() == 0 {
        return Err(Error::new(
            ErrorKind::Conflict,
            "A robot is learning already: wait for it, or stop it.",
        ));
    }
    training::enqueue(&mut tx, scope, STEP_KIND, id, format!("robot:{id}:0")).await?;
    let r = get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(r)
}

pub async fn rename(tx: &mut Tx, id: Uuid, name: &str) -> Result<Robot, Error> {
    let name = training::a_name(name)?;
    sqlx::query("UPDATE robots SET name = $2 WHERE id = $1")
        .bind(id)
        .bind(name)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    get(tx, id).await
}

/// Stops it: the worker ends the step it is at.
pub async fn stop(tx: &mut Tx, id: Uuid) -> Result<Robot, Error> {
    sqlx::query(
        "UPDATE robots SET status = 'stopped', finished_at = now()
         WHERE id = $1 AND status IN ('queued', 'training')",
    )
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    get(tx, id).await
}

/// Deletes a robot and its report. Its files stay in Files, where the person deletes them.
pub async fn delete(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    let gone = sqlx::query("DELETE FROM robots WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    if gone.rows_affected() == 0 {
        return Err(Error::not_found());
    }
    Ok(())
}

/// The points of a curve that are numbers, at most as many as the program gives.
fn curve(v: &Value) -> Vec<(f64, f64)> {
    let point = |p: &Value| Some((p.get(0)?.as_f64()?, p.get(1)?.as_f64()?));
    v.as_array()
        .map(|points| points.iter().filter_map(point).take(200).collect())
        .unwrap_or_default()
}

/// Does the next step of a robot, and asks for the one after.
pub async fn step(desk: &Desk<'_>, id: Uuid) -> Result<(), Error> {
    let mut tx = desk.tx().await?;
    let r = find(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    let Some(r) = r.filter(|r| r.status.working()) else {
        desk.leave(id).await;
        return Ok(());
    };
    let Ok(folder) = kit(desk.db, desk.workshop).await? else {
        return fail(desk, &r, "no_workshop").await;
    };
    let open = Desk::opened(&folder);
    let there = Opened {
        client: desk.client,
        id,
        open: &open,
    };
    if r.status == Status::Queued {
        prepare(desk, &there, &r).await?;
    }
    let ended = match desk.run(PROGRAM, &there, "step", Some(id)).await? {
        Ended::TooMuch => desk.run(PROGRAM, &there, "skip", Some(id)).await?,
        other => other,
    };
    let progress = match ended {
        Ended::Gone => {
            desk.leave(id).await;
            return Ok(());
        }
        Ended::TooMuch => return fail(desk, &r, "too_slow").await,
        Ended::Refused(code) => return fail(desk, &r, code).await,
        Ended::Said(v) => v,
    };
    let count = |k: &str| progress[k].as_i64().and_then(|n| i32::try_from(n).ok());
    let (Some(part), Some(parts)) = (count("part"), count("parts")) else {
        return fail(desk, &r, "crashed").await;
    };
    if progress["done"].as_bool() == Some(true) {
        return finish(desk, &there, &r, parts, curve(&progress["curve"])).await;
    }
    let mut tx = desk.tx().await?;
    sqlx::query(
        "UPDATE robots SET part = least($2, $3), parts = $3, curve = $4
         WHERE id = $1 AND status IN ('queued', 'training') AND $2 >= 0 AND $3 > 0",
    )
    .bind(id)
    .bind(part)
    .bind(parts)
    .bind(Json(curve(&progress["curve"])))
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    // A step that only gave up processors did not move forward: its key is its own.
    let key = format!("robot:{id}:{part}:{}", new_id());
    training::enqueue(&mut tx, desk.scope, STEP_KIND, id, key).await?;
    tx.commit().await.map_err(db_err)
}

async fn prepare(desk: &Desk<'_>, there: &Opened<'_>, r: &Robot) -> Result<(), Error> {
    there.write(PROGRAM.file, SOURCE.as_bytes()).await?;
    let job = json!({ "task": r.task, "name": r.name, "seconds": r.minutes * 60, "varied": r.varied });
    there.write("job.json", job.to_string().as_bytes()).await?;
    let mut tx = desk.tx().await?;
    sqlx::query("UPDATE robots SET status = 'training' WHERE id = $1 AND status = 'queued'")
        .bind(r.id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)
}

async fn finish(
    desk: &Desk<'_>,
    there: &Opened<'_>,
    r: &Robot,
    parts: i32,
    curve: Vec<(f64, f64)>,
) -> Result<(), Error> {
    let staged = there.take(desk.stores, "report.json", MAX_REPORT).await?;
    let read = tokio::fs::read(&staged.path).await;
    staged.discard().await;
    let Ok(report) = serde_json::from_slice::<Report>(&read.map_err(Error::internal)?) else {
        return fail(desk, r, "crashed").await;
    };
    let name = r.name.replace(['/', '\\'], "-");
    let mut kept = Vec::new();
    for (path, name) in [
        ("episode.scene.json", format!("{name}.scene.json")),
        ("policy.json", format!("{name}.policy.json")),
    ] {
        match desk.keep(there, path, name, r.id).await? {
            Ok(file) => kept.push(file),
            Err(code) => {
                put_away(desk, &kept).await?;
                return fail(desk, r, code).await;
            }
        }
    }
    let mut tx = desk.tx().await?;
    let done = sqlx::query(
        "UPDATE robots SET status = 'ready', part = $2, parts = $2, curve = $3, report = $4,
                scene_file_id = $5, policy_file_id = $6, finished_at = now()
         WHERE id = $1 AND status = 'training'",
    )
    .bind(r.id)
    .bind(parts)
    .bind(Json(curve))
    .bind(Json(&report))
    .bind(kept[0])
    .bind(kept[1])
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    let there_still = done.rows_affected() == 1;
    if there_still {
        tell(desk, &mut tx, r, Some(report.better)).await?;
    }
    tx.commit().await.map_err(db_err)?;
    if !there_still {
        // Stopped in between: nothing is left of it.
        put_away(desk, &kept).await?;
    }
    desk.leave(r.id).await;
    Ok(())
}

async fn put_away(desk: &Desk<'_>, kept: &[Uuid]) -> Result<(), Error> {
    let mut tx = desk.tx().await?;
    for file in kept {
        files::trash(&mut tx, *file).await?;
    }
    tx.commit().await.map_err(db_err)
}

/// Ends it without a result.
async fn fail(desk: &Desk<'_>, r: &Robot, code: &str) -> Result<(), Error> {
    let mut tx = desk.tx().await?;
    let done = sqlx::query(
        "UPDATE robots SET status = 'failed', error = $2, finished_at = now()
         WHERE id = $1 AND status IN ('queued', 'training')",
    )
    .bind(r.id)
    .bind(code)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    if done.rows_affected() == 1 {
        tell(desk, &mut tx, r, None).await?;
    }
    tx.commit().await.map_err(db_err)?;
    desk.leave(r.id).await;
    Ok(())
}

/// The worker tried enough times.
pub async fn give_up(desk: &Desk<'_>, id: Uuid) -> Result<(), Error> {
    let mut tx = desk.tx().await?;
    let r = find(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    match r {
        Some(r) => fail(desk, &r, "unavailable").await,
        None => Ok(()),
    }
}

/// Says in the inbox how it ended.
async fn tell(desk: &Desk<'_>, tx: &mut Tx, r: &Robot, better: Option<Better>) -> Result<(), Error> {
    let locale: String = sqlx::query_scalar("SELECT locale FROM users WHERE id = app_user()")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    let texts = bragnan_notify::text::texts(&locale);
    let (title, body) = match better {
        Some(Better::Yes) => (texts.training_ready_title, texts.robot_better),
        Some(Better::Unsure) => (texts.training_ready_title, texts.robot_unsure),
        Some(Better::No) => (texts.training_ready_title, texts.robot_no_better),
        None => (texts.training_failed_title, texts.robot_failed),
    };
    bragnan_notify::notify(
        tx,
        bragnan_notify::New {
            user_id: desk.scope.user_id,
            kind: "training.finished",
            title: bragnan_notify::text::fill(title, &[("name", &r.name)]),
            body: Some(body.to_owned()),
            subject: json!({ "kind": "robot", "id": r.id }),
            priority: bragnan_notify::Priority::Normal,
            group_key: Some("training".into()),
            dedup_key: Some(format!("robot:{}", r.id)),
        },
    )
    .await
    .map(drop)
}

#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Training (ADR-0114) from the table to the answers, against the real container engine: the steps, what is
//! kept of them, and what is left behind. The kit is a stand-in whose Python plays the program's part, since
//! the real one weighs gigabytes: the program itself has its own tests (`kits/training/test_table.py`).
//! Needs Docker.

mod common;

use std::io::Write as _;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use bragnan_agent::robots;
use bragnan_agent::tools::training as tools;
use bragnan_agent::tools::workshop::WorkshopAccess;
use bragnan_agent::tools::{Registry, ToolCtx, ToolError, ToolOutput};
use bragnan_agent::training::{self, Ask, Better, Desk, Goal, Missing, New, Status, UseStatus};
use bragnan_core::error::ErrorKind;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_files::{self as files, Limits, Stores, Upload};
use bragnan_sandbox::client::SandboxClient;
use bragnan_sandbox::docker::Docker;
use bragnan_sandbox::testing::{controller_with_workshops, workshop_image};
use bragnan_storage::stage::stage_bytes;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

const LIMITS: Limits = Limits {
    default_quota: None,
    scanning: false,
};

/// Answers as the program does; the column to foresee says how it goes.
const STAND_IN: &str = r#"#!/usr/bin/python3
import json, os, signal, sys, time

word = sys.argv[2]
assert "Trains a model on a table" in open(sys.argv[1]).read()
job = json.load(open("job.json"))


def say(value):
    print("a library that talks")
    print(json.dumps(value))
    sys.exit()


if word == "predict":
    assert open("model.onnx").read() == "a model"
    lines = open("rows.csv").read().splitlines()
    with open("predictions.csv", "w") as f:
        f.write("\n".join([lines[0] + ",rent"] + [line + ",800" for line in lines[1:]]))
    first = [{"line": line, "separator": job["separator"], "rent": 800} for line in lines[1:]]
    say({"done": True, "rows": len(lines) - 1, "column": "rent", "missing": ["town"], "first": first})

target = job["target"]
part = int(open("part").read()) if os.path.exists("part") else 0
if target == "refused":
    say({"refused": "too_few_rows"})
if target == "strange":
    say({"refused": "<b>rm -rf</b>"})
if target == "broken":
    raise SystemExit("no answer at all")
if target == "long" and part == 1:
    time.sleep(120)
if target == "heavy" and part == 1 and word == "step":
    os.kill(os.getpid(), signal.SIGKILL)
assert word == "step" or (target == "heavy" and part == 1)
part += 1
open("part", "w").write(str(part))
if part == 3:
    open("model.onnx", "w").write("a model")
    json.dump(
        {
            "rows": {"learned": 80, "aside": 20, "by_time": None},
            "columns": [{"name": "size", "kind": "number"}, {"name": "town", "kind": "category"}],
            "left_out": [], "notes": [], "baseline": {"mean_error": 200.5}, "tried": [],
            "method": "forest", "card": {"format": 1}, "measures": {"mean_error": 40.25}, "better": "yes",
            "matters": [{"name": "size", "share": 1.0}],
        },
        open("report.json", "w"),
    )
say({"done": part == 3, "part": part, "parts": 3, "tried": []})
"#;

/// The kit's folder, removed with its test. Its name is of no real kit: the volume is the one of the
/// installations of this computer.
struct Kit {
    folder: String,
}

impl Kit {
    async fn new(client: &SandboxClient, id: &str, stand_in: &str) -> Self {
        let folder = format!("{id}-2099.{}", &Uuid::new_v4().simple().to_string()[..12]);
        // Listing the kits creates their volume.
        client.kits().await.unwrap();
        let script = format!(
            "set -e; d=/opt/kits/{folder}; mkdir -p $d/env/bin; cat > $d/env/bin/python; chmod +x $d/env/bin/python; \
             echo '{{\"id\":\"{id}\",\"version\":\"2099\"}}' > $d/kit.json"
        );
        in_volume(&script, stand_in);
        Self { folder }
    }
}

impl Drop for Kit {
    fn drop(&mut self) {
        in_volume(&format!("rm -rf /opt/kits/{}", self.folder), "");
    }
}

fn in_volume(script: &str, input: &str) {
    let mut child = Command::new("docker")
        .args([
            "run",
            "--rm",
            "-i",
            "--network",
            "none",
            "--user",
            "65534:65534",
            "--memory",
            "128m",
        ])
        .args(["-v", "bragnan-kits:/opt/kits", "--entrypoint", "sh"])
        .args([workshop_image().as_str(), "-c", script])
        .stdin(Stdio::piped())
        .spawn()
        .expect("docker run");
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    assert!(child.wait().unwrap().success());
}

struct Lab {
    db: Db,
    client: SandboxClient,
    docker: Docker,
    stores: Arc<Stores>,
    ada: Scope,
    bob: Scope,
    kit: Kit,
}

impl Lab {
    async fn new() -> Self {
        let (client, docker) = controller_with_workshops(256).await;
        let db = fresh_db().await;
        let dir = std::env::temp_dir().join(format!("bragnan-training-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let stores = Stores::new(common::env(), dir);
        let tenant = Uuid::now_v7();
        let ada = common::seed(&db, tenant, "ada@example.test", false).await;
        let bob = common::seed(&db, tenant, "bob@example.test", false).await;
        let kit = Kit::new(&client, "ml", STAND_IN).await;
        Self {
            db,
            client,
            docker,
            stores,
            ada,
            bob,
            kit,
        }
    }

    async fn install(&self, folder: &str) {
        sqlx::query(
            "INSERT INTO instance_kits (kit, version, folder, state)
             VALUES (split_part($1, '-', 1), '1', $1, 'ready') ON CONFLICT (kit) DO UPDATE SET folder = $1",
        )
        .bind(folder)
        .execute(self.db.system())
        .await
        .unwrap();
    }

    fn desk(&self) -> Desk<'_> {
        Desk {
            db: &self.db,
            client: &self.client,
            stores: &self.stores,
            limits: LIMITS,
            workshop: true,
            scope: self.ada,
        }
    }

    async fn file(&self, name: &str, body: &str) -> Uuid {
        let staged = stage_bytes(&self.stores.staging_dir(), body.as_bytes())
            .await
            .unwrap();
        let up = Upload {
            name: name.into(),
            ..Default::default()
        };
        let f = files::store_upload(&self.db, &self.stores, self.ada, &up, &staged, LIMITS)
            .await
            .unwrap();
        staged.discard().await;
        f.id
    }

    async fn start(&self, file_id: Uuid, target: &str) -> Result<Uuid, bragnan_core::Error> {
        let new = New {
            name: format!("About {target}"),
            file_id,
            goal: Goal::Number,
            target: target.into(),
            order: None,
            ignore: vec![],
        };
        training::start(&self.db, &self.stores, self.ada, &new, None)
            .await
            .map(|t| t.id)
    }

    async fn get(&self, id: Uuid) -> training::Training {
        let mut tx = self.db.scoped(self.ada).await.unwrap();
        training::get(&mut tx, id).await.unwrap()
    }

    /// Does the steps one after the other, as the worker does.
    async fn work(&self, id: Uuid) -> training::Training {
        for _ in 0..5 {
            self.desk().step(id).await.unwrap();
            let t = self.get(id).await;
            if !t.status.working() {
                return t;
            }
        }
        panic!("it never ends");
    }

    /// Whether the workshop of a training, or of a use of a model, is still there.
    async fn left(&self, id: Uuid) -> bool {
        self.docker
            .volume_exists(&format!("bragnan-workshop-{}", id.simple()))
            .await
            .unwrap()
    }
}

/// A table with a column for each way it can go.
const TABLE: &str =
    "size;town;rent;refused;strange;broken;long;heavy\n42,5;Lyon;800;1;1;1;1;1\n50;Paris;1500;2;2;2;2;2\n";

#[tokio::test]
async fn a_model_is_trained_step_by_step_and_answers() {
    let lab = Lab::new().await;
    let table = lab.file("rents.csv", TABLE).await;

    // What is missing is said, one thing after the other.
    assert_eq!(
        training::kit(&lab.db, false).await.unwrap(),
        Err(Missing::Workshop)
    );
    assert_eq!(training::kit(&lab.db, true).await.unwrap(), Err(Missing::Kit));
    lab.install("ml-2026.12").await;
    assert_eq!(
        training::kit(&lab.db, true).await.unwrap(),
        Err(Missing::KitUpdate)
    );
    lab.install(&lab.kit.folder).await;
    assert_eq!(
        training::kit(&lab.db, true).await.unwrap(),
        Ok(lab.kit.folder.clone())
    );

    // A wrong column is refused at once, and a second training while one goes on.
    let wrong = lab.start(table, "price").await.unwrap_err();
    assert_eq!(wrong.fields[0].field, "target");
    let id = lab.start(table, "rent").await.unwrap();
    let second = lab.start(table, "rent").await.unwrap_err();
    assert_eq!(second.kind, ErrorKind::Conflict);

    // One step, one job; the workshop is there in between.
    lab.desk().step(id).await.unwrap();
    let t = lab.get(id).await;
    assert_eq!((t.status, t.part, t.parts), (Status::Training, 1, 3));
    assert!(lab.left(id).await);
    let jobs: i64 = sqlx::query_scalar("SELECT count(*) FROM jobs WHERE kind = $1")
        .bind(training::STEP_KIND)
        .fetch_one(lab.db.system())
        .await
        .unwrap();
    assert_eq!(jobs, 2);

    let t = lab.work(id).await;
    assert_eq!((t.status, t.part, t.error), (Status::Ready, 3, None));
    let report = t.report.unwrap();
    assert_eq!((report.better, report.rows.aside), (Better::Yes, 20));
    assert!(!lab.left(id).await);
    let mut tx = lab.db.scoped(lab.ada).await.unwrap();
    let model = files::download(&mut tx, t.model_file_id.unwrap(), None)
        .await
        .unwrap();
    assert_eq!((model.name.as_str(), model.size), ("About rent.onnx", 7));
    let told: (String, String) = sqlx::query_as("SELECT title, body FROM notifications")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert!(told.0.contains("About rent"), "{told:?}");
    tx.commit().await.unwrap();

    // Asked with rows typed by hand: nothing is added to Files.
    let typed = |column: &str| Ask {
        file_id: None,
        rows: Some(vec![[(column.to_owned(), "42".to_owned())].into()]),
    };
    let ask = async |what: Ask| training::ask(&lab.db, &lab.stores, lab.ada, id, &what).await;
    let refused = ask(typed("floor")).await.unwrap_err();
    assert_eq!(refused.fields[0].code, "unknown_column");
    let one = ask(typed("size")).await.unwrap();
    lab.desk().predict(one.id).await.unwrap();
    // With a table: a copy with the answers.
    let whole = ask(Ask {
        file_id: Some(table),
        rows: None,
    })
    .await
    .unwrap();
    lab.desk().predict(whole.id).await.unwrap();
    let mut tx = lab.db.scoped(lab.ada).await.unwrap();
    let one = training::prediction(&mut tx, one.id).await.unwrap();
    assert_eq!((one.status, one.result_file_id), (UseStatus::Ready, None));
    let said = one.result.unwrap();
    assert_eq!((said.rows, &said.first[0]["line"]), (1, &json!("42")));
    let whole = training::prediction(&mut tx, whole.id).await.unwrap();
    assert_eq!(whole.result.unwrap().first[1]["separator"], ";");
    let copy = files::download(&mut tx, whole.result_file_id.unwrap(), None)
        .await
        .unwrap();
    assert_eq!(copy.name, "rents (About rent).csv");
    tx.commit().await.unwrap();
    assert!(!lab.left(one.id).await && !lab.left(whole.id).await);

    // Its file in the trash, the model answers nothing; taken out of it, it does again.
    let mut tx = lab.db.scoped(lab.ada).await.unwrap();
    files::trash(&mut tx, model.file_id).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(lab.get(id).await.model_file_id, None);
    assert_eq!(ask(typed("size")).await.unwrap_err().fields[0].code, "model_gone");
    let mut tx = lab.db.scoped(lab.ada).await.unwrap();
    files::restore(&mut tx, model.file_id).await.unwrap();
    tx.commit().await.unwrap();
    ask(typed("size")).await.unwrap();

    // Nobody else sees any of it.
    let mut tx = lab.db.scoped(lab.bob).await.unwrap();
    assert!(training::list(&mut tx).await.unwrap().is_empty());
    assert_eq!(
        training::get(&mut tx, id).await.unwrap_err().kind,
        ErrorKind::NotFound
    );
    assert!(training::predictions(&mut tx, id).await.unwrap().is_empty());
}

#[tokio::test]
async fn a_training_that_cannot_end_says_why_and_leaves_nothing() {
    let lab = Lab::new().await;
    lab.install(&lab.kit.folder).await;
    let table = lab.file("rents.csv", TABLE).await;
    // What the program says is never repeated as it is.
    for (target, code) in [
        ("refused", "too_few_rows"),
        ("strange", "crashed"),
        ("broken", "crashed"),
    ] {
        let id = lab.start(table, target).await.unwrap();
        let t = lab.work(id).await;
        assert_eq!(
            (t.status, t.error.as_deref()),
            (Status::Failed, Some(code)),
            "{target}"
        );
        assert!(!lab.left(id).await, "{target}");
    }
    // A method that asks too much of the server is left out, and the others go on.
    let id = lab.start(table, "heavy").await.unwrap();
    assert_eq!(lab.work(id).await.status, Status::Ready);

    // Stopped in the middle of a step: the step ends at once.
    let id = lab.start(table, "long").await.unwrap();
    lab.desk().step(id).await.unwrap();
    let stop = async {
        tokio::time::sleep(Duration::from_secs(2)).await;
        let mut tx = lab.db.scoped(lab.ada).await.unwrap();
        training::stop(&mut tx, id).await.unwrap();
        tx.commit().await.unwrap();
    };
    let desk = lab.desk();
    let step = tokio::time::timeout(Duration::from_secs(40), desk.step(id));
    let (step, ()) = tokio::join!(step, stop);
    step.expect("the step ends").unwrap();
    assert_eq!(lab.get(id).await.status, Status::Stopped);
    assert!(!lab.left(id).await);

    // The table deleted before the first step.
    let id = lab.start(table, "rent").await.unwrap();
    let mut tx = lab.db.scoped(lab.ada).await.unwrap();
    files::trash(&mut tx, table).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(lab.work(id).await.error.as_deref(), Some("file_gone"));
}

#[tokio::test]
async fn the_assistant_trains_and_asks() {
    let lab = Lab::new().await;
    let table = lab.file("rents.csv", TABLE).await;
    let registry = Registry::builtin().with_workshop(Some(WorkshopAccess {
        client: lab.client.clone(),
        stores: lab.stores.clone(),
        limits: LIMITS,
    }));
    let run = common::run_job(&lab.db, lab.ada, "Train a model on my rents")
        .await
        .run_id;
    let call = async |name: &str, args: Value| -> Result<ToolOutput, ToolError> {
        let tool = registry.get(name).unwrap();
        bragnan_agent::tools::validate(tool.def(), &args).unwrap();
        let ctx = ToolCtx {
            db: lab.db.clone(),
            scope: lab.ada,
            run_id: run,
            step_id: Uuid::now_v7(),
            idempotency_key: format!("{run}:test"),
            cancel: CancellationToken::new(),
            embedder: None,
            envelope: common::env(),
            outside: false,
            plain: Default::default(),
        };
        tool.call(ctx, args).await
    };
    let train =
        |target: &str| json!({ "name": "Rents", "file_id": table, "target": target, "goal": "number" });

    // Without the kit, it says what to ask for.
    let Err(ToolError::Missing(kit)) = call(tools::TRAIN, train("rent")).await else {
        panic!("the kit is missing");
    };
    assert!(kit.told().contains("request_feature `kit`"), "{}", kit.told());
    lab.install(&lab.kit.folder).await;
    // A misspelled column: the right ones are given.
    let Err(ToolError::Invalid(why)) = call(tools::TRAIN, train("Rent")).await else {
        panic!("there is no such column");
    };
    assert!(why.contains("size, town, rent"), "{why}");

    // The worker's part, beside the calls that wait for it. An answer is given before its workshop is
    // deleted: what is begun is ended, or the workshop would stay on this computer.
    let asked = std::cell::Cell::new(false);
    let working = async {
        loop {
            let next: Option<(Uuid, bool)> = sqlx::query_as(
                "SELECT id, true FROM trainings WHERE status IN ('queued', 'training')
                 UNION ALL SELECT id, false FROM training_predictions WHERE status = 'queued' LIMIT 1",
            )
            .fetch_optional(lab.db.system())
            .await
            .unwrap();
            match next {
                Some((id, true)) => lab.desk().step(id).await.unwrap(),
                Some((id, false)) => lab.desk().predict(id).await.unwrap(),
                None if asked.get() => break,
                None => tokio::time::sleep(Duration::from_millis(200)).await,
            }
        }
    };
    let asking = async {
        let out = call(tools::TRAIN, train("rent")).await.unwrap();
        assert!(out.content.contains("better than a guess"), "{}", out.content);
        let subject = out.subject.unwrap();
        assert_eq!(subject.kind, "training");
        let id = subject.id;
        let rows = json!({ "training_id": id, "rows": [{ "size": 42.5, "town": null }] });
        let out = call(tools::ASK, rows).await.unwrap();
        assert!(out.content.contains("\"rent\":800"), "{}", out.content);
        let listed = call(tools::MANAGE, json!({ "action": "list" })).await.unwrap();
        assert!(listed.content.contains(&id.to_string()), "{}", listed.content);
        call(tools::MANAGE, json!({ "action": "delete", "training_id": id }))
            .await
            .unwrap();
        let gone = call(tools::MANAGE, json!({ "action": "look", "training_id": id })).await;
        assert!(matches!(gone, Err(ToolError::Invalid(_))));
        asked.set(true);
    };
    tokio::join!(working, asking);
}

/// Plays the part of the robots' program; its name says how it goes.
const ROBOT: &str = r#"#!/usr/bin/python3
import json, os, sys

assert "Has a robot learn by trying" in open(sys.argv[1]).read()
job = json.load(open("job.json"))
assert job["task"] == "hop" and job["seconds"] == 300 and job["varied"] is True
part = int(open("part").read()) if os.path.exists("part") else 0
if job["name"] == "Heavy" and sys.argv[2] == "step":
    os.kill(os.getpid(), 9)
if job["name"] == "Heavy":
    print(json.dumps({"refused": "too_slow"}))
    sys.exit()
part += 1
open("part", "w").write(str(part))
if part == 2:
    tries = {"metres": 0.1, "seconds": 0.5, "fell": 20}
    json.dump(
        {
            "score": "metres", "tries": 900, "learned_seconds": 300, "measured": 20, "longest": 8.0,
            "nothing": tries, "trained": {**tries, "metres": 6.5}, "changed": tries, "better": "yes",
            "holds": "no", "curve": [[1, 2]], "html": "<b>",
        },
        open("report.json", "w"),
    )
    open("episode.scene.json", "w").write('{"bodies": []}')
    open("policy.json", "w").write("{}")
curve = [[90.0, 0.4], ["<b>", 1], [180.0, 6.5]][: part + 1]
print("\n" + json.dumps({"done": part == 2, "part": part, "parts": 2, "curve": curve}))
"#;

#[tokio::test]
async fn a_robot_learns_step_by_step_and_leaves_a_scene() {
    let lab = Lab::new().await;
    let kit = Kit::new(&lab.client, "simulation", ROBOT).await;
    assert_eq!(robots::kit(&lab.db, true).await.unwrap(), Err(Missing::Kit));
    lab.install(&kit.folder).await;
    assert_eq!(robots::kit(&lab.db, true).await.unwrap(), Ok(kit.folder.clone()));

    let new = |name: &str, minutes: i32| robots::New {
        name: name.into(),
        task: robots::Task::Hop,
        minutes: Some(minutes),
        varied: true,
    };
    let start = async |new: robots::New| robots::start(&lab.db, lab.ada, &new).await;
    assert_eq!(
        start(new("Hopper", 7)).await.unwrap_err().fields[0].field,
        "minutes"
    );
    let id = start(new("Hopper", 5)).await.unwrap().id;
    assert_eq!(start(new("Two", 5)).await.unwrap_err().kind, ErrorKind::Conflict);
    let get = async |id: Uuid| {
        let mut tx = lab.db.scoped(lab.ada).await.unwrap();
        robots::get(&mut tx, id).await.unwrap()
    };

    // The curve can be followed; what is not a number in it is dropped.
    robots::step(&lab.desk(), id).await.unwrap();
    let r = get(id).await;
    assert_eq!((r.status, r.part, r.parts), (Status::Training, 1, 2));
    assert_eq!(r.curve.0, [(90.0, 0.4)]);
    robots::step(&lab.desk(), id).await.unwrap();
    let r = get(id).await;
    assert_eq!((r.status, r.part, r.error), (Status::Ready, 2, None));
    assert_eq!(r.curve.0, [(90.0, 0.4), (180.0, 6.5)]);
    let report = r.report.unwrap();
    assert_eq!((report.better, report.holds), (Better::Yes, robots::Holds::No));
    assert!(!lab.left(id).await);
    let mut tx = lab.db.scoped(lab.ada).await.unwrap();
    let mut names = Vec::new();
    for file in [r.scene_file_id, r.policy_file_id] {
        names.push(files::get(&mut tx, file.unwrap()).await.unwrap().name);
    }
    assert_eq!(names, ["Hopper.scene.json", "Hopper.policy.json"]);
    tx.commit().await.unwrap();

    // Too heavy even with less, then stopped before it starts: nothing is left of either.
    let heavy = start(new("Heavy", 5)).await.unwrap().id;
    robots::step(&lab.desk(), heavy).await.unwrap();
    let r = get(heavy).await;
    assert_eq!((r.status, r.error.as_deref()), (Status::Failed, Some("too_slow")));
    assert!(!lab.left(heavy).await);
    let stopped = start(new("Stopped", 5)).await.unwrap().id;
    let mut tx = lab.db.scoped(lab.ada).await.unwrap();
    robots::stop(&mut tx, stopped).await.unwrap();
    tx.commit().await.unwrap();
    robots::step(&lab.desk(), stopped).await.unwrap();
    assert_eq!(get(stopped).await.status, Status::Stopped);

    // Somebody else's is not theirs to see.
    let mut tx = lab.db.scoped(lab.bob).await.unwrap();
    assert_eq!(
        robots::get(&mut tx, id).await.unwrap_err().kind,
        ErrorKind::NotFound
    );
    assert!(robots::list(&mut tx).await.unwrap().is_empty());
}

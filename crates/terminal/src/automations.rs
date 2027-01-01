//! The automations, from a terminal: what they do, their last runs, their pause, what waits for the person (a change
//! Bragnan proposes, ADR-0194, or a program to approve, ADR-0066), and asking Bragnan to repair or change one (ADR-0187).

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

use crate::ask;
use crate::show::{clean, short};
use crate::talk;
use crate::things::{Out, pick, rows, tail, text};
use bragnan_paired::http::{Client, part};

const PATH: &str = "/api/v1/automations";

/// What is asked when nothing is said.
const REPAIR: &str = "Repair this automation: find out why its last run failed, and correct it.";

/// What waits for the person, or how it is.
fn state(a: &Value) -> &'static str {
    if a["proposal"].is_object() {
        "proposes a change"
    } else if a["script_pending"] == true {
        "program to approve"
    } else if a["gave_up"] == true && text(a, "status") != "active" {
        "paused: it kept failing"
    } else if text(a, "status") == "active" {
        "on"
    } else {
        "paused"
    }
}

pub fn when(a: &Value) -> String {
    match text(a, "trigger") {
        "schedule" => format!("{} ({})", text(a, "schedule"), text(a, "timezone")),
        "event" => match text(a, "event_kind") {
            "words.said" => {
                let words = rows(&a["event_filter"]["words"]);
                let words: Vec<&str> = words.iter().filter_map(Value::as_str).collect();
                format!("when you write: {}", words.join(", "))
            }
            kind => format!("on {kind}"),
        },
        "once" => text(a, "run_at").to_owned(),
        other => other.to_owned(),
    }
}

/// One line for each part that changes.
fn changes(p: &Value) -> Vec<String> {
    let shown = |v: &Value| match v {
        Value::Bool(true) => "yes".to_owned(),
        Value::Bool(false) => "no".to_owned(),
        Value::Null => "not set".to_owned(),
        v => clean(v.as_str().unwrap_or_default()),
    };
    [
        ("prompt", "Request"),
        ("only_new", "Only when something is new"),
        ("schedule", "When"),
        ("inbox", "Its tasks go to your inbox"),
    ]
    .iter()
    .filter(|(key, _)| !p["after"][*key].is_null())
    .map(|(key, name)| {
        let (before, after) = (shown(&p["before"][*key]), shown(&p["after"][*key]));
        match *key {
            "prompt" => format!("{name}, now:\n  {before}\n{name}, proposed:\n  {after}"),
            _ => format!("{name}: {before} → {after}"),
        }
    })
    .collect()
}

fn why(p: &Value) -> String {
    match (p["reason"].as_str(), text(p, "why")) {
        (Some(said), _) => clean(said),
        (None, "list_gone") => "The list where it puts its tasks was deleted, so it fails each time.".into(),
        _ => String::new(),
    }
}

async fn all(client: &mut Client) -> Result<Value> {
    let all = client.get(PATH).await?;
    // Reminders have a place of their own.
    Ok(Value::Array(
        rows(&all)
            .iter()
            .filter(|a| text(a, "purpose") != "reminder")
            .cloned()
            .collect(),
    ))
}

async fn one(client: &mut Client, said: &str) -> Result<Value> {
    let all = all(client).await?;
    Ok(pick(rows(&all), said, "id", "name")?.clone())
}

fn path_of(a: &Value, rest: &str) -> String {
    format!("{PATH}/{}{rest}", part(text(a, "id")))
}

pub async fn list(client: &mut Client, out: Out) -> Result<()> {
    let all = all(client).await?;
    let table = rows(&all)
        .iter()
        .map(|a| {
            vec![
                tail(text(a, "id")),
                state(a).to_owned(),
                short(&when(a), 40),
                short(text(a, "name"), 60),
            ]
        })
        .collect();
    let none = "No automation yet. Ask Bragnan for something to watch or to repeat.";
    out.list(&all, &["ID", "STATE", "WHEN", "NAME"], table, none);
    Ok(())
}

/// One run: when, how it ended, and why.
fn ran(r: &Value) -> String {
    let why = match (text(r, "error_code"), text(r, "ending")) {
        ("", "") => String::new(),
        ("", ending) => format!(" ({ending})"),
        (code, _) => format!(" ({code})"),
    };
    clean(&format!(
        "{} {}{why}",
        text(r, "scheduled_for"),
        text(r, "status")
    ))
}

fn waits_for_its_time(r: &Value) -> bool {
    text(r, "trigger") == "later" && text(r, "status") == "queued"
}

/// What one put off, the next one first.
async fn waiting(client: &mut Client, a: &Value) -> Result<Vec<Value>> {
    let runs = client.get(&path_of(a, "/runs?limit=200")).await?;
    let mut all: Vec<Value> = rows(&runs)
        .iter()
        .filter(|r| waits_for_its_time(r))
        .cloned()
        .collect();
    all.sort_by(|x, y| text(x, "scheduled_for").cmp(text(y, "scheduled_for")));
    Ok(all)
}

fn put_off(r: &Value) -> String {
    let what = match text(r, "note") {
        "" => "what its program found".to_owned(),
        note => short(note, 120),
    };
    clean(&format!(
        "Waits until {} ({}): {what}",
        text(r, "scheduled_for"),
        tail(text(r, "id"))
    ))
}

/// Starts now, or cancels, what one put off.
pub async fn later(client: &mut Client, said: &str, start: bool, run: Option<&str>, out: Out) -> Result<()> {
    let a = one(client, said).await?;
    let all = waiting(client, &a).await?;
    let r = match run {
        Some(end) => all.iter().find(|r| text(r, "id").ends_with(end)),
        None => all.first(),
    };
    let Some(r) = r else {
        anyhow::bail!("nothing of this automation waits for a later time")
    };
    let action = if start { "now" } else { "cancel" };
    let path = format!("{PATH}/runs/{}/{action}", part(text(r, "id")));
    let done = client.post(&path, &json!({})).await?;
    out.done(
        &done,
        if start {
            "It starts within a minute."
        } else {
            "Cancelled: it will not be done."
        },
    );
    Ok(())
}

pub async fn show(client: &mut Client, said: &str, out: Out) -> Result<()> {
    let a = one(client, said).await?;
    let mut lines = vec![
        clean(text(&a, "name")),
        format!("{}, {}", clean(&when(&a)), state(&a)),
    ];
    let asked = text(&a["action_config"], "prompt");
    if !asked.is_empty() {
        lines.push(format!("Asks Bragnan: {}", clean(asked)));
    }
    let rules = text(&a["action_config"], "rules");
    if !rules.is_empty() {
        lines.push(format!("Your instructions, read at each wake: {}", clean(rules)));
    }
    if a["script_pending"] == true {
        lines.push(format!(
            "A program waits for you: bragnan automations approve {}",
            tail(text(&a, "id"))
        ));
    }
    if a["script_always"] == true {
        lines.push("New versions of its program run without asking, within the one that runs.".to_owned());
    }
    if a["action_config"]["only_new"] == true {
        lines.push("You hear of it only when something is new.".to_owned());
    }
    if a["action_config"]["for_space"] == true {
        lines.push("It answers everybody in a shared space: bragnan spaces automations <space>".to_owned());
    }
    if a["action_config"]["past_limits"] == false {
        lines.push("It stops at the limits of one request, with what it has.".to_owned());
    }
    match text(&a, "in_brief") {
        "told" => lines.push("Your morning brief tells it, on the days both come.".to_owned()),
        "proposed" => lines.push(format!(
            "It comes around the time of your morning brief, which can tell it: bragnan automations brief {} in",
            tail(text(&a, "id"))
        )),
        _ => {}
    }
    if let Some(counts) = counted(&a["counts"]) {
        lines.push(counts);
    }
    // What waits for its time is said apart from what ran.
    let waits = waiting(client, &a).await?;
    for w in &waits {
        lines.push(put_off(w));
    }
    if !waits.is_empty() {
        lines.push(format!(
            "  bragnan automations later {0} start, or {0} cancel",
            tail(text(&a, "id"))
        ));
    }
    let runs = client.get(&path_of(&a, "/runs?limit=5")).await?;
    let over = || rows(&runs).iter().filter(|r| !waits_for_its_time(r));
    lines.extend(over().map(|r| format!("  {}", ran(r))));
    if over().next().is_some_and(|r| text(r, "status") == "failed") {
        lines.push(format!(
            "\nThe last run failed. bragnan automations ask {} asks Bragnan to repair it.",
            tail(text(&a, "id"))
        ));
    }
    if a["proposal"].is_object() {
        lines.push(format!("\nBragnan proposes a change. {}", why(&a["proposal"])));
        lines.extend(changes(&a["proposal"]));
        lines.push(format!(
            "\nbragnan automations approve {0}, or decline {0}",
            tail(text(&a, "id"))
        ));
    }
    out.done(&a, &lines.join("\n"));
    Ok(())
}

pub async fn pause(client: &mut Client, said: &str, paused: bool, out: Out) -> Result<()> {
    let a = one(client, said).await?;
    let now = client
        .put(&path_of(&a, "/paused"), &json!({ "paused": paused }))
        .await?;
    out.done(&now, &format!("{}: {}.", clean(text(&now, "name")), state(&now)));
    Ok(())
}

/// Whether its requests go on past the limits the instance sets for one request.
pub async fn limits(client: &mut Client, said: &str, past: bool, out: Out) -> Result<()> {
    let a = one(client, said).await?;
    let now = client
        .put(&path_of(&a, "/past-limits"), &json!({ "past_limits": past }))
        .await?;
    out.done(
        &now,
        if past {
            "It goes on past the limits of one request, as often as the instance allows. Your budgets still stop it."
        } else {
            "It stops at the limits of one request, with what it has."
        },
    );
    Ok(())
}

/// How the person wants its work done each time its program wakes Bragnan: shown, written again, or taken away.
pub async fn rules(client: &mut Client, said: &str, words: &[String], none: bool, out: Out) -> Result<()> {
    let a = one(client, said).await?;
    let words = words.join(" ");
    if words.trim().is_empty() && !none {
        let there = text(&a["action_config"], "rules");
        out.done(
            &a,
            &match there.is_empty() {
                true => format!(
                    "No instructions. Write them: bragnan automations rules {} \"Always with a picture\"",
                    tail(text(&a, "id"))
                ),
                false => clean(there),
            },
        );
        return Ok(());
    }
    let wanted = if none { Value::Null } else { json!(words) };
    let now = client
        .put(&path_of(&a, "/rules"), &json!({ "rules": wanted }))
        .await?;
    out.done(
        &now,
        if none {
            "It has no instructions of yours any more."
        } else {
            "Kept. Bragnan reads them each time the program wakes it."
        },
    );
    Ok(())
}

/// How its latest runs ended.
fn counted(counts: &Value) -> Option<String> {
    let of = |key: &str| counts[key].as_i64().unwrap_or_default();
    let (done, stopped, failed) = (of("done"), of("stopped"), of("failed"));
    (done + stopped + failed > 0)
        .then(|| format!("In the last 30 days: {done} done, {stopped} stopped at a limit, {failed} failed."))
}

/// Whether the morning brief tells it; nothing: as the brief says for what comes around its time.
pub async fn in_brief(client: &mut Client, said: &str, told: Option<bool>, out: Out) -> Result<()> {
    let a = one(client, said).await?;
    let now = client
        .put(&path_of(&a, "/in-brief"), &json!({ "in_brief": told }))
        .await?;
    out.done(
        &now,
        if text(&now, "in_brief") == "told" {
            "Your morning brief tells it, on the days both come. On the other days it comes alone."
        } else {
            "It comes alone."
        },
    );
    Ok(())
}

pub async fn run(client: &mut Client, said: &str, out: Out) -> Result<()> {
    let a = one(client, said).await?;
    let queued = client.post(&path_of(&a, "/run"), &json!({})).await?;
    out.done(&queued, "It starts within a minute.");
    Ok(())
}

/// Who calls, in words.
fn caller(scheme: &str) -> &'static str {
    match scheme {
        "github" => "GitHub",
        "stripe" => "Stripe",
        "standard" => "a service that follows Standard Webhooks",
        "address" => "a service without signature: the address itself is the secret",
        "bragnan" => "a program of yours",
        _ => "nobody yet: calls are refused",
    }
}

/// What became of a call, and what to do about it.
fn arrived(outcome: &str) -> &'static str {
    match outcome {
        "started" => "started",
        "ping" => "the service only checked the address",
        "test" => "tried by you",
        "repeated" => "already received: nothing started twice",
        "unsigned" => {
            "refused: nothing proves where it comes from (is it the right service, and does it have the secret?)"
        }
        "signature" => "refused: made with another secret (copy it again, or replace it on both sides)",
        "late" => "refused: its time is too far from this server's (check both clocks)",
        "too_large" => "refused: too large (choose fewer events or details in the service)",
        "too_many" => "refused: too many this hour (choose fewer events in the service)",
        "paused" => "refused: the automation is paused",
        _ => "",
    }
}

async fn hook(client: &mut Client, said: &str) -> Result<Value> {
    let a = one(client, said).await?;
    ensure!(
        text(&a, "trigger") == "webhook",
        "no service starts this one: it runs {}",
        when(&a)
    );
    Ok(a)
}

/// Where a service calls to start it, and what arrived lately.
pub async fn webhook(client: &mut Client, said: &str, out: Out) -> Result<()> {
    let a = hook(client, said).await?;
    let hook = client.get(&path_of(&a, "/webhook-calls")).await?;
    let mut lines = vec![
        format!("Called by: {}", caller(text(&a, "webhook_scheme"))),
        format!("Address: {}", clean(text(&hook, "url"))),
    ];
    if rows(&hook["calls"]).is_empty() {
        lines.push("Nothing arrived yet.".to_owned());
    }
    for c in rows(&hook["calls"]) {
        let named = |key: &str, before: &str| match text(c, key) {
            "" => String::new(),
            said => format!("{before}{said}"),
        };
        lines.push(clean(&format!(
            "  {}{}: {}{}",
            text(c, "received_at"),
            named("event", " "),
            arrived(text(c, "outcome")),
            named("host", ", by the other address "),
        )));
    }
    out.done(&hook, &lines.join("\n"));
    Ok(())
}

/// Says which service calls, with its secret: made here, or typed when the service makes it.
pub async fn called_by(client: &mut Client, said: &str, from: &str, yes: bool, out: Out) -> Result<()> {
    let a = hook(client, said).await?;
    let replaces = !text(&a, "webhook_scheme").is_empty();
    if replaces && !yes && !ask::sure("What the service has now stops working at once. Go on?")? {
        return Ok(());
    }
    let mut body = json!({ "scheme": if from == "program" { "bragnan" } else { from } });
    let theirs = matches!(from, "stripe" | "standard");
    if theirs {
        let hook = client.get(&path_of(&a, "/webhook-calls")).await?;
        eprintln!(
            "Give this address to the service, which then shows a secret: {}",
            clean(text(&hook, "url"))
        );
        body["secret"] = ask::password("Its secret (whsec_…): ")?.into();
    }
    let made = client.post(&path_of(&a, "/webhook-secret"), &body).await?;
    let mut lines = vec![format!("Address: {}", clean(text(&made, "url")))];
    match text(&made, "secret") {
        "" if theirs => lines.push("The secret is saved.".to_owned()),
        "" => lines.push("The address holds the secret: copy it now, it is not shown again.".to_owned()),
        secret => lines.push(format!(
            "Secret: {}\nCopy it now: it is not shown again.",
            clean(secret)
        )),
    }
    out.done(&made, &lines.join("\n"));
    Ok(())
}

/// Starts it as if the service had called.
pub async fn try_webhook(client: &mut Client, said: &str, out: Out) -> Result<()> {
    let a = hook(client, said).await?;
    let queued = client.post(&path_of(&a, "/webhook-test"), &json!({})).await?;
    out.done(
        &queued,
        "It starts within a minute, as if the service had called.",
    );
    Ok(())
}

/// What a version of a program may do, one thing a line.
fn may(v: &Value) -> Vec<String> {
    let list = |v: &Value| {
        rows(v)
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", ")
    };
    let sites = list(&v["sites"]);
    let wakes = v["max_wakes_per_day"].as_i64().unwrap_or(0);
    let mut lines = vec![
        format!("Reaches: {}", if sites.is_empty() { "no site" } else { &sites }),
        match wakes {
            0 => "Wakes Bragnan: never".to_owned(),
            n => format!(
                "Wakes Bragnan: at most {n} a day, and asks: {}",
                text(v, "wake_prompt")
            ),
        },
    ];
    lines.extend(
        rows(&v["uses"])
            .iter()
            .map(|u| format!("In Bragnan, by itself: {}", used(u))),
    );
    lines.extend(rows(&v["permissions"]).iter().map(|p| {
        format!(
            "Without asking you: {}, up to {} a day",
            text(p, "label"),
            p["per_day"]
        )
    }));
    lines.push(match v["test"]["ok"].as_bool() {
        Some(true) => match v["test"]["tests"]["ran"].as_u64() {
            Some(n) => format!("Test: passed, and the {n} checks written with it too"),
            None => "Test: passed".to_owned(),
        },
        Some(false) => "Test: failed".to_owned(),
        None => "Test: none".to_owned(),
    });
    lines.iter().map(|l| clean(l)).collect()
}

/// What a program does in Bragnan by itself, in words.
fn used(u: &Value) -> String {
    let (name, most) = (text(u, "name"), format!("up to {} a day", u["per_day"]));
    match text(u, "tool") {
        "find_rows" => format!("reads the table “{name}”"),
        "save_rows" => format!("adds and changes rows of the table “{name}”"),
        "list_tasks" => "reads your tasks".into(),
        "create_task" => "creates tasks".into(),
        "update_task" => "changes your tasks".into(),
        "find_files" => "looks for your files by name".into(),
        "read_file" => "reads your files".into(),
        "write_file" => "writes text files in your Files".into(),
        "calendar_list_events" => "reads your calendars".into(),
        "calendar_create_event" => format!("adds events to your calendars, {most}"),
        "api_read" => format!("reads from {name}"),
        "api_write" => format!("sends to {name} ({}), {most}", text(u, "operation")),
        other => other.to_owned(),
    }
}

/// Answers the change Bragnan proposes, once each part of it was shown.
async fn answer_change(client: &mut Client, a: &Value, accept: bool, yes: bool, out: Out) -> Result<()> {
    let p = &a["proposal"];
    if accept && !yes {
        eprintln!("{}\n\n{}\n", why(p), changes(p).join("\n"));
        if !ask::sure("Accept this change?")? {
            return Ok(());
        }
    }
    let path = path_of(a, &format!("/proposals/{}", part(text(p, "id"))));
    let now = client.post(&path, &json!({ "accept": accept })).await?;
    let said = if accept {
        "Accepted."
    } else {
        "Declined: it stays as it was."
    };
    out.done(&now, said);
    Ok(())
}

/// Answers what waits: the change Bragnan proposes, or the version of the program, once it was shown whole.
pub async fn answer(client: &mut Client, said: &str, how: Answer, yes: bool, out: Out) -> Result<()> {
    let a = one(client, said).await?;
    if a["proposal"].is_object() && how != Answer::Always {
        return answer_change(client, &a, how == Answer::Once, yes, out).await;
    }
    let versions = client.get(&path_of(&a, "/script")).await?;
    let v = rows(&versions)
        .iter()
        .find(|v| text(v, "status") == "pending")
        .with_context(|| format!("nothing waits for you in “{}”", clean(text(&a, "name"))))?;
    let path = path_of(&a, &format!("/script/{}", part(text(v, "id"))));
    if how == Answer::No {
        let now = client.post(&format!("{path}/reject"), &json!({})).await?;
        out.done(&now, "Declined. This version will never run.");
        return Ok(());
    }
    if !yes {
        let shown: Vec<String> = text(v, "code").lines().map(clean).collect();
        if let Some(why) = v["reason"].as_str() {
            eprintln!("{}\n", clean(why));
        }
        eprintln!("{}\n\n{}\n", clean(text(v, "summary")), may(v).join("\n"));
        eprintln!("{}\n", shown.join("\n"));
        if let Some(tests) = v["tests"].as_str() {
            let shown: Vec<String> = tests.lines().map(clean).collect();
            eprintln!("Its tests:\n\n{}\n", shown.join("\n"));
        }
        let question = match how {
            Answer::Always => {
                "Approve this program, and let the next versions run without asking you, as long as their test \
                 passes and they go no further?"
            }
            _ => "Approve this program?",
        };
        if !ask::sure(question)? {
            return Ok(());
        }
    }
    let always = how == Answer::Always;
    let now = client
        .post(&format!("{path}/approve?always={always}"), &json!({}))
        .await?;
    out.done(&now, "Approved. It runs from its next time.");
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Once,
    /// And the next versions, within this one.
    Always,
    No,
}

/// The next versions of its program run without asking, or ask again.
pub async fn always(client: &mut Client, said: &str, on: bool, out: Out) -> Result<()> {
    let a = one(client, said).await?;
    let now = client
        .put(&path_of(&a, "/script/always"), &json!({ "always": on }))
        .await?;
    out.done(
        &now,
        if on {
            "New versions run once their test passes, unless they go further than the one that runs."
        } else {
            "Each new version asks you."
        },
    );
    Ok(())
}

/// Asks Bragnan to repair or change it, and follows the answer: each change is approved here like in any request.
pub async fn ask(client: &mut Client, said: &str, words: &str, out: Out) -> Result<u8> {
    let a = one(client, said).await?;
    let wanted = match words.trim() {
        "" => REPAIR,
        words => words,
    };
    let asked = client
        .post(&path_of(&a, "/ask"), &json!({ "text": wanted }))
        .await?;
    let id = text(&asked["run"], "id").to_owned();
    ensure!(!id.is_empty(), "the instance did not say which request it is");
    talk::watched(client, &id, out).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_automation_says_how_it_is_and_how_it_went() {
        let a = json!({ "status": "active", "trigger": "schedule", "schedule": "0 8 * * *", "timezone": "Europe/Paris" });
        assert_eq!((state(&a), when(&a).as_str()), ("on", "0 8 * * * (Europe/Paris)"));
        let a = json!({ "status": "paused", "trigger": "event", "event_kind": "table.row_added" });
        assert_eq!((state(&a), when(&a).as_str()), ("paused", "on table.row_added"));
        let r = json!({ "scheduled_for": "2027-01-04T07:00:00Z", "status": "failed", "error_code": "no_provider" });
        assert_eq!(ran(&r), "2027-01-04T07:00:00Z failed (no_provider)");
    }

    #[test]
    fn an_automation_says_what_waits_for_the_person() {
        let p = json!({
            "why": "better", "reason": "It says the same each day.",
            "before": { "only_new": false, "schedule": "0 * * * *" },
            "after": { "only_new": true, "schedule": "0 8 * * *" }
        });
        assert_eq!(
            changes(&p),
            [
                "Only when something is new: no → yes",
                "When: 0 * * * * → 0 8 * * *"
            ]
        );
        assert_eq!(why(&p), "It says the same each day.");
        let a = json!({ "status": "active", "proposal": p, "trigger": "event", "event_kind": "words.said",
                        "event_filter": { "words": ["visa", "passport"] } });
        assert_eq!(state(&a), "proposes a change");
        assert_eq!(when(&a), "when you write: visa, passport");
        let a = json!({ "status": "paused", "proposal": null, "gave_up": true });
        assert_eq!(state(&a), "paused: it kept failing");
    }

    #[test]
    fn a_program_says_all_it_may_do_before_it_is_approved() {
        let v = json!({
            "sites": ["a.example", "b.example"], "max_wakes_per_day": 2, "wake_prompt": "Sum it up.",
            "permissions": [{ "tool": "browser_act", "per_day": 3, "label": "job applications" }],
            "uses": [
                { "tool": "find_rows", "on": "1", "name": "Offers" },
                { "tool": "api_write", "on": "2", "name": "Blog", "operation": "POST /posts", "per_day": 2 },
            ],
            "test": { "ok": false },
        });
        assert_eq!(
            may(&v),
            [
                "Reaches: a.example, b.example",
                "Wakes Bragnan: at most 2 a day, and asks: Sum it up.",
                "In Bragnan, by itself: reads the table “Offers”",
                "In Bragnan, by itself: sends to Blog (POST /posts), up to 2 a day",
                "Without asking you: job applications, up to 3 a day",
                "Test: failed",
            ]
        );
        let v = json!({ "sites": [], "max_wakes_per_day": 0, "permissions": [], "test": null });
        assert_eq!(
            may(&v),
            ["Reaches: no site", "Wakes Bragnan: never", "Test: none"]
        );
    }
}

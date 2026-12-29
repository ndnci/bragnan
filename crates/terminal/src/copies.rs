//! What connected services hold, copied into tables (ADR-0243): the same as the box above the rows of a table.

use anyhow::Result;
use serde_json::{Value, json};

use crate::show::{clean, short};
use crate::things::{Out, pick, rows, tail, text};
use bragnan_paired::http::{Client, part};

const PATH: &str = "/api/v1/copies";

fn count(c: &Value, name: &str) -> i64 {
    c[name].as_i64().unwrap_or_default()
}

fn so_far(c: &Value) -> String {
    match c["total"].as_i64() {
        Some(total) if total >= count(c, "copied") => format!("{} of {total}", count(c, "copied")),
        _ => count(c, "copied").to_string(),
    }
}

/// Why it waits or is stuck, in words.
fn why(code: &str) -> &'static str {
    match code {
        "rate_limited" => "the service asks to slow down",
        "unreachable" => "the service does not answer",
        "key_refused" => "the service refuses the key",
        "not_connected" => "the service is not connected any more",
        "refused" => "the service refuses what is asked",
        "unexpected_answer" => "the service answers in another way than before",
        "another_address" => "the service sends to another address, where the key never goes",
        "goes_round" => "the service gives the same page again and again",
        "table_full" => "the table is full",
        "table_gone" => "the table was deleted, or you can no longer write in it",
        _ => "something went wrong on this server",
    }
}

fn state(c: &Value) -> String {
    let reason = why(text(c, "error_code"));
    match text(c, "status") {
        "running" => match c["resume_at"].as_str() {
            Some(at) => format!("waits until {}: {reason}", clean(at)),
            None => "under way".into(),
        },
        "stuck" => format!("stuck: {reason}"),
        "done" => "done".into(),
        _ => "stopped".into(),
    }
}

pub async fn list(client: &mut Client, out: Out) -> Result<()> {
    let all = client.get(PATH).await?;
    let table = rows(&all)
        .iter()
        .map(|c| {
            vec![
                tail(text(c, "id")),
                short(text(c, "service"), 24),
                short(text(c, "table_name"), 24),
                so_far(c),
                state(c),
            ]
        })
        .collect();
    let none = "Nothing was copied from a connected service. Ask your assistant: `bragnan chat`.";
    out.list(&all, &["ID", "FROM", "INTO", "ROWS", "STATE"], table, none);
    Ok(())
}

/// `resume` or `stop`: what is copied stays in both.
pub async fn act(client: &mut Client, said: &str, act: &str, out: Out) -> Result<()> {
    let all = client.get(PATH).await?;
    let one = pick(rows(&all), said, "id", "service")?;
    let now = client
        .post(&format!("{PATH}/{}/{act}", part(text(one, "id"))), &json!({}))
        .await?;
    out.done(
        &now,
        &format!(
            "{} into {}: {}, {} rows.",
            clean(text(&now, "service")),
            clean(text(&now, "table_name")),
            state(&now),
            so_far(&now)
        ),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_says_how_far_it_is_and_why_it_waits() {
        let mut c = json!({ "status": "running", "copied": 40, "total": 200 });
        assert_eq!(
            (so_far(&c).as_str(), state(&c).as_str()),
            ("40 of 200", "under way")
        );
        c["resume_at"] = "2026-12-29T11:00:00Z".into();
        c["error_code"] = "rate_limited".into();
        assert_eq!(
            state(&c),
            "waits until 2026-12-29T11:00:00Z: the service asks to slow down"
        );
        c["status"] = "stuck".into();
        c["error_code"] = "key_refused".into();
        c["total"] = Value::Null;
        assert_eq!(
            (so_far(&c).as_str(), state(&c).as_str()),
            ("40", "stuck: the service refuses the key")
        );
    }
}

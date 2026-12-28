//! The calls the assistant joins, from a terminal (ADR-0222): the same as Calendar, Calls.

use anyhow::{Result, bail};
use serde_json::{Value, json};

use crate::ask;
use crate::show::{clean, short};
use crate::things::{Out, rows, tail, text};
use bragnan_paired::http::{Client, part};

const PATH: &str = "/api/v1/attended-calls";

fn state(c: &Value) -> String {
    match (text(c, "state"), text(c, "why")) {
        (s, _) if s != "over" && c["leaving"] == true => "leaving".into(),
        ("coming", _) => "on its way".into(),
        ("waiting", _) => "waits to be let in".into(),
        ("in", _) => "there".into(),
        (_, "ended") => "over".into(),
        (_, "left") => "left when you asked".into(),
        (_, "quiet") => "left: nobody spoke any more".into(),
        (_, "too_long") => "left: it lasted too long".into(),
        (_, "not_let_in") => "nobody let it in".into(),
        (_, "refused") => "it was refused".into(),
        (_, "account") => "it takes an account".into(),
        (_, "password") => "it takes the right password".into(),
        (_, "no_such_call") => "there is no such call".into(),
        (_, "budget") => "left: your budget is spent".into(),
        (_, why) => format!("over: {}", why.replace('_', " ")),
    }
}

fn length(c: &Value) -> String {
    let s = c["seconds"].as_i64().unwrap_or(0);
    format!("{}:{:02}", s / 60, s % 60)
}

pub async fn list(client: &mut Client, out: Out) -> Result<()> {
    let all = client.get(PATH).await?;
    let table = rows(&all["calls"])
        .iter()
        .map(|c| {
            vec![
                tail(text(c, "id")),
                length(c),
                state(c),
                text(c, "host").to_owned(),
                short(text(c, "title"), 50),
            ]
        })
        .collect();
    let none = "No call yet. `bragnan ask \"Join this call and make the notes: <link>\"` sends your assistant to one.";
    out.list(&all, &["ID", "LENGTH", "STATE", "WHERE", "CALL"], table, none);
    Ok(())
}

pub async fn leave(client: &mut Client, yes: bool, out: Out) -> Result<()> {
    let all = client.get(PATH).await?;
    let Some(call) = rows(&all["calls"]).iter().find(|c| text(c, "state") != "over") else {
        bail!("Your assistant is in no call.");
    };
    let sure = format!(
        "Leave {}? What was said until now is kept, and the notes are made.",
        clean(text(call, "title"))
    );
    if !yes && !ask::sure(&sure)? {
        return Ok(());
    }
    let path = format!("{PATH}/{}/leave", part(text(call, "id")));
    let now = client.post(&path, &json!({})).await?;
    out.done(&now, "It leaves within half a minute.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_says_where_it_stands() {
        let c = json!({ "state": "in", "leaving": true, "seconds": 125 });
        assert_eq!((state(&c).as_str(), length(&c).as_str()), ("leaving", "2:05"));
        let c = json!({ "state": "over", "why": "not_let_in", "leaving": false });
        assert_eq!(state(&c), "nobody let it in");
        let c = json!({ "state": "over", "why": "no_browser" });
        assert_eq!(state(&c), "over: no browser");
    }
}

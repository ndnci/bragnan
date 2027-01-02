//! What the assistant proposes to change (ADR-0140), shown and answered in a terminal: after the answer that
//! proposes it, and with the inbox for what people asked of those who may decide.

use anyhow::Result;
use serde_json::{Value, json};

use crate::ask;
use crate::show::{Ink, clean};
use bragnan_paired::http::{Client, Refused, part};

pub const ASKED: &str = "/api/v1/proposals";

/// What can be answered here: the key, what it does, the word of the API.
fn ways(p: &Value) -> Vec<(char, &'static str, &'static str)> {
    let step = p["step"].as_str().unwrap_or_default();
    // Signed in without a password, too long ago: only a new sign-in proves who it is.
    let locked = p["needs_password"] == true && p["has_password"] != true;
    let mine = p["mine"] == true;
    let mut ways = match step {
        "apply" | "password" if !locked => vec![('y', "accept", "accept")],
        "done" if !mine => vec![('y', "tell them it is done", "accept")],
        "ask" => vec![('a', "ask an administrator", "ask")],
        _ => Vec::new(),
    };
    if !matches!(step, "wait" | "answered") {
        ways.push(('n', if mine { "no, thanks" } else { "decline" }, "decline"));
        ways.push(('l', "leave it for later", ""));
    }
    ways
}

/// What the person reads of it, line by line.
fn lines(p: &Value, site: &str) -> Vec<String> {
    let text = |v: &Value| clean(v.as_str().unwrap_or_default());
    let mut lines = Vec::new();
    let step = p["step"].as_str().unwrap_or_default();
    for said in [&p["about"], &p["note"]] {
        lines.extend(text(said).lines().map(str::to_owned));
    }
    for c in p["changes"].as_array().into_iter().flatten() {
        let shown = |v: &Value| match (v.as_str(), c["toggle"] == true) {
            (None, _) => "not set".to_owned(),
            (Some("true"), true) => "on".to_owned(),
            (Some(_), true) => "off".to_owned(),
            (Some(_), _) => text(v),
        };
        let name = c["name"]
            .as_str()
            .map(|n| format!("{}: ", clean(n)))
            .unwrap_or_default();
        lines.push(if matches!(step, "ask" | "wait") {
            format!("{name}{}", shown(&c["after"]))
        } else {
            format!("{name}{} → {}", shown(&c["before"]), shown(&c["after"]))
        });
    }
    if p["outside"] == true {
        lines.push(
            "It had read content from outside, which could try to steer it: check the values.".to_owned(),
        );
    }
    let screen = format!("{site}{}", p["path"].as_str().unwrap_or("/"));
    lines.push(match step {
        "screen" => format!(
            "It needs a key, which you type yourself: bragnan admin set {}\nOr in the app: {screen}",
            text(&p["target"])
        ),
        "open" => format!("It is set in the app: {screen}"),
        "command" => format!(
            "Run this on the server, in the folder of Bragnan: {}",
            text(&p["command"])
        ),
        "ask" => "An administrator decides, and sees the reason above.".to_owned(),
        "wait" => "Your administrators have it: you will be told of their answer.".to_owned(),
        "managed" => "Whoever runs the server sets this: it cannot be changed here.".to_owned(),
        "done" => "It is already so.".to_owned(),
        _ if p["kind"] == "show" => {
            "It already works. This puts its screens back in your menus, for you only.".to_owned()
        }
        _ if p["kind"] == "personal" => "It is for you only.".to_owned(),
        _ => "It is for everyone on this Bragnan.".to_owned(),
    });
    lines
}

/// Shows one, and asks for an answer when somebody can give it. False when nobody did.
async fn decide(client: &mut Client, p: &Value, ink: Ink) -> Result<bool> {
    let name = clean(p["name"].as_str().unwrap_or_default());
    let title = if p["mine"] == true {
        format!("Your assistant proposes a setting: {name}")
    } else {
        let who = clean(p["user_name"].as_str().unwrap_or_default());
        format!("{who} asks for a setting: {name}")
    };
    eprintln!("\n{} {}", ink.warning("?"), ink.bold(&title));
    let site = client.site().to_owned();
    for line in lines(p, &site).iter().flat_map(|l| l.lines()) {
        eprintln!("  {line}");
    }
    let ways = ways(p);
    if ways.is_empty() || !ask::someone() {
        return Ok(ways.is_empty());
    }
    for (key, what, _) in &ways {
        eprintln!("  [{key}] {what}");
    }
    let said = loop {
        let Some(line) = ask::line("> ")? else {
            return Ok(false);
        };
        if let Some((_, _, said)) = ways
            .iter()
            .find(|(k, ..)| line.eq_ignore_ascii_case(&k.to_string()))
        {
            break *said;
        }
    };
    if said.is_empty() {
        return Ok(true);
    }
    let body = if said == "accept" && p["needs_password"] == true {
        json!({ "password": ask::password("Your password: ")? })
    } else {
        json!({})
    };
    let path = format!("{ASKED}/{}/{said}", part(p["id"].as_str().unwrap_or_default()));
    match client.post(&path, &body).await {
        Ok(now) => {
            eprintln!(
                "  {}",
                match (now["status"].as_str(), now["kind"].as_str()) {
                    (Some("accepted"), Some("part")) => "It is being installed: it takes a few minutes.",
                    (Some("accepted"), _) => "Done.",
                    (Some("asked"), _) => "Sent to your administrators.",
                    _ => "Left as it is.",
                }
            );
            Ok(true)
        }
        // A wrong password, or answered in the app meanwhile: said, and what follows goes on.
        Err(e) if e.downcast_ref::<Refused>().is_some() => {
            eprintln!("  {}", ink.warning(&clean(&e.to_string())));
            Ok(true)
        }
        Err(e) => Err(e),
    }
}

/// After an answer: what it proposed and nobody answered.
pub async fn offer(client: &mut Client, ids: &[String], ink: Ink) -> Result<()> {
    for id in ids {
        let p = client.get(&format!("{ASKED}/{}", part(id))).await?;
        if p["step"] != "answered" && !decide(client, &p, ink).await? {
            break;
        }
    }
    Ok(())
}

/// What people asked for, one by one.
pub async fn answer(client: &mut Client, ink: Ink) -> Result<()> {
    let asked = client.get(ASKED).await?;
    for p in asked.as_array().into_iter().flatten() {
        if !decide(client, p, ink).await? {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_can_be_answered_follows_the_step() {
        let keys = |p: Value| ways(&p).iter().map(|(k, ..)| *k).collect::<String>();
        assert_eq!(keys(json!({ "step": "apply", "mine": true })), "ynl");
        assert_eq!(keys(json!({ "step": "ask", "mine": true })), "anl");
        assert_eq!(keys(json!({ "step": "screen", "mine": true })), "nl");
        assert_eq!(keys(json!({ "step": "wait", "mine": true })), "");
        assert_eq!(keys(json!({ "step": "done", "mine": false })), "ynl");
        // Nobody proves who they are here: it waits for a new sign-in.
        let locked = json!({ "step": "password", "needs_password": true, "has_password": false });
        assert_eq!(keys(locked), "nl");
    }

    #[test]
    fn a_member_does_not_read_what_a_setting_is_now() {
        let mut p = json!({ "step": "apply", "note": "To send the film", "kind": "instance",
            "changes": [{ "name": null, "before": "512", "after": "1024", "toggle": false }] });
        assert_eq!(
            lines(&p, "https://b.example")[..2],
            ["To send the film", "512 → 1024"]
        );
        p["step"] = json!("ask");
        p["changes"][0]["before"] = Value::Null;
        assert_eq!(lines(&p, "https://b.example")[1], "1024");
        p["step"] = json!("open");
        p["path"] = json!("/admin/server");
        assert!(lines(&p, "https://b.example")[2].ends_with("https://b.example/admin/server"));
    }
}

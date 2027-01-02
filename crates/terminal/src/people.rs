//! Who is in a shared space and who is invited into it, from a terminal (ADR-0302): the same as People in the app.

use anyhow::{Result, ensure};
use serde_json::{Value, json};

use crate::show::{clean, short};
use crate::spaces::shared;
use crate::things::{self, Out, pick, rows, tail, text};
use bragnan_paired::http::{Client, part};

const INVITED: &str = "/api/v1/me/invitations";

/// Who an invitation is for: the name of somebody who has an account here, or an address.
fn whom(invitation: &Value) -> &str {
    match text(invitation, "invitee_name") {
        "" => text(invitation, "email"),
        name => name,
    }
}

/// The members, then those who have not answered.
pub async fn members(client: &mut Client, space: &str, out: Out) -> Result<()> {
    let spaces = shared(client).await?;
    let id = text(pick(&spaces, space, "id", "name")?, "id");
    let members = client
        .get(&format!("/api/v1/workspaces/{}/members", part(id)))
        .await?;
    let sent = client.get("/api/v1/invitations").await?;
    let waiting: Vec<&Value> = rows(&sent)
        .iter()
        .filter(|i| text(i, "workspace_id") == id)
        .collect();
    let there = rows(&members).iter().map(|m| {
        vec![
            short(text(m, "display_name"), 32),
            clean(text(m, "email")),
            text(m, "role").to_owned(),
            String::new(),
        ]
    });
    let invited = waiting.iter().map(|i| {
        vec![
            short(text(i, "invitee_name"), 32),
            clean(text(i, "email")),
            text(i, "role").to_owned(),
            format!("invited, until {}", things::when(i, "expires_at")),
        ]
    });
    let table = there.chain(invited).collect();
    let all = json!({ "members": members, "invitations": waiting });
    out.list(&all, &["NAME", "EMAIL", "ROLE", ""], table, "Nobody is there.");
    Ok(())
}

/// Invites somebody: by an address, or by the name of who has an account here.
pub async fn invite(client: &mut Client, space: &str, who: &str, role: &str, out: Out) -> Result<()> {
    let spaces = shared(client).await?;
    let space = pick(&spaces, space, "id", "name")?;
    let (id, place) = (text(space, "id"), clean(text(space, "name")));
    let who = who.trim();
    if who.contains('@') {
        let body = json!({ "email": who, "workspace_id": id, "role": role, "send_email": false });
        let made = client.post("/api/v1/invitations", &body).await?;
        let said = format!(
            "{} is invited into {place}. Give them this link, which is not shown again:\n{}",
            clean(who),
            clean(text(&made, "link"))
        );
        out.done(&made, &said);
        return Ok(());
    }
    let at = format!("/api/v1/workspaces/{}/findable?q={}", part(id), part(who));
    let found = client.get(&at).await?;
    ensure!(
        !rows(&found).is_empty(),
        "nobody by this name among those you can invite. An email address works for anybody."
    );
    let person = pick(rows(&found), who, "id", "display_name")?;
    let body = json!({ "user_id": person["id"], "role": role });
    let made = client
        .post(&format!("/api/v1/workspaces/{}/invitations", part(id)), &body)
        .await?;
    let said = format!(
        "{} is invited into {place}. They are told in Bragnan, and join once they accept.",
        clean(text(person, "display_name"))
    );
    out.done(&made, &said);
    Ok(())
}

/// What the person answers to an invitation.
pub enum Answer {
    Accept,
    Decline,
}

/// The invitations that wait for the person, or their answer to one.
pub async fn invitations(client: &mut Client, answer: Option<(&str, Answer)>, out: Out) -> Result<()> {
    let mine = client.get(INVITED).await?;
    let Some((said, answer)) = answer else {
        let table = rows(&mine)
            .iter()
            .map(|i| {
                vec![
                    tail(text(i, "id")),
                    short(text(i, "workspace_name"), 32),
                    short(text(i, "invited_by_name"), 32),
                    text(i, "role").to_owned(),
                    things::when(i, "expires_at"),
                ]
            })
            .collect();
        let none = "No invitation waits for you.";
        out.list(&mine, &["ID", "SPACE", "FROM", "AS", "UNTIL"], table, none);
        return Ok(());
    };
    let one = pick(rows(&mine), said, "id", "workspace_name")?;
    let place = clean(text(one, "workspace_name"));
    let (id, said) = (
        &one["id"],
        match answer {
            Answer::Accept => format!("You are in {place}."),
            Answer::Decline => format!("The invitation into {place} is declined."),
        },
    );
    match answer {
        Answer::Accept => {
            client
                .post(&format!("{INVITED}/accept"), &json!({ "id": id }))
                .await?
        }
        Answer::Decline => {
            client
                .delete(&format!("/api/v1/invitations/{}", part(text(one, "id"))))
                .await?
        }
    };
    out.done(&json!({ "id": id }), &said);
    Ok(())
}

/// Takes back an invitation that waits.
pub async fn take_back(client: &mut Client, space: &str, who: &str, out: Out) -> Result<()> {
    let spaces = shared(client).await?;
    let id = text(pick(&spaces, space, "id", "name")?, "id");
    let sent = client.get("/api/v1/invitations").await?;
    let waiting: Vec<Value> = rows(&sent)
        .iter()
        .filter(|i| text(i, "workspace_id") == id)
        .map(|i| json!({ "id": i["id"], "who": whom(i) }))
        .collect();
    let one = pick(&waiting, who, "id", "who")?;
    client
        .delete(&format!("/api/v1/invitations/{}", part(text(one, "id"))))
        .await?;
    let said = format!("The invitation of {} is taken back.", clean(text(one, "who")));
    out.done(&json!({ "id": one["id"] }), &said);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_invitation_is_for_a_name_or_an_address() {
        assert_eq!(whom(&json!({ "invitee_name": "Kim", "email": null })), "Kim");
        assert_eq!(
            whom(&json!({ "invitee_name": null, "email": "kim@example.org" })),
            "kim@example.org"
        );
    }
}

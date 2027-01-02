//! The email that carries an invitation's link (B-012), to someone who may never have heard of
//! Bragnan: it says who invites, to what, for how long, and that it can be ignored.

use bragnan_core::Error;
use bragnan_db::{Db, Scope, Tx, db_err, sqlx};
use bragnan_vault::Envelope;
use uuid::Uuid;

use crate::clip;
use crate::email::{Email, Mailer, SmtpMailer};
use crate::outgoing::Outgoing;
use crate::text::{fill, texts};

/// Whom an invitation goes to, and what it says.
pub struct Invited<'a> {
    pub to: &'a str,
    pub inviter: &'a str,
    pub space: Option<&'a str>,
    pub link: &'a str,
    pub days: i64,
}

/// Sends it in the language of whoever invites, the only one known here. `None`: it left. Otherwise why not:
/// `unavailable` when the instance cannot send email, or what the mail server answered.
pub async fn send(
    outgoing: &Outgoing,
    db: &Db,
    envelope: &Envelope,
    scope: Scope,
    invited: &Invited<'_>,
) -> Result<Option<&'static str>, Error> {
    let Some(account) = outgoing.load(db.system(), envelope).await? else {
        return Ok(Some("unavailable"));
    };
    let mut tx = db.scoped(scope).await?;
    let locale: String = sqlx::query_scalar("SELECT locale FROM users WHERE id = app_user()")
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    let Invited {
        to,
        inviter,
        space,
        link,
        days,
    } = *invited;
    let email = email(&locale, to, inviter, space, link, days);
    Ok(SmtpMailer::new(account)
        .send(&email)
        .await
        .err()
        .map(|e| e.code()))
}

/// Says it in Bragnan to whoever is invited, when they have an account here (ADR-0302). In the transaction of whoever
/// just invited them: they share no space yet, so the database checks the invitation itself.
pub async fn tell(tx: &mut Tx, invitation: Uuid) -> Result<(), Error> {
    let Some((locale, space, by)): Option<(String, String, String)> = sqlx::query_as(
        "SELECT a.locale, i.workspace_name, i.invited_by_name FROM app_invited_account($1) a
         JOIN invitations i ON i.id = $1 WHERE i.workspace_name IS NOT NULL",
    )
    .bind(invitation)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    else {
        return Ok(());
    };
    let t = texts(&locale);
    let title = fill(t.space_invited, &[("name", &by), ("space", &space)]);
    sqlx::query("SELECT app_notify_invited($1, $2, $3)")
        .bind(invitation)
        .bind(clip(title.trim(), 300))
        .bind(t.space_invited_body)
        .execute(&mut **tx)
        .await
        .map(|_| ())
        .map_err(db_err)
}

/// Invitations whose days are over: they wait for no answer any more.
pub async fn expired<'e, E>(exec: E) -> Result<u64, Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    sqlx::query(
        "UPDATE notifications n SET settled = true, next_reminder_at = NULL, read_at = coalesce(n.read_at, now())
           FROM invitations i
          WHERE i.expires_at <= now() AND n.dedup_key = 'space.invited:' || i.id AND NOT n.settled",
    )
    .execute(exec)
    .await
    .map(|r| r.rows_affected())
    .map_err(db_err)
}

/// `link` opens the invitation, for `days` days.
pub fn email(locale: &str, to: &str, inviter: &str, space: Option<&str>, link: &str, days: i64) -> Email {
    let t = texts(locale);
    let vars = [("name", inviter), ("space", space.unwrap_or_default())];
    let (subject, first) = match space {
        Some(_) => (t.invitation_space_title, t.invitation_space_body),
        None => (t.invitation_title, t.invitation_body),
    };
    Email {
        to: to.into(),
        subject: fill(subject, &vars),
        text: format!(
            "{}\n\n{}\n{link}\n\n{}\n\n-- \n{}",
            fill(first, &vars),
            t.invitation_link,
            fill(t.invitation_days, &[("days", &days.to_string())]),
            fill(t.invitation_footer, &vars),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_invitation_says_who_where_and_for_how_long() {
        let link = "https://b.example.test/invite#token=bgi_x";
        let mail = email("en", "bob@example.test", "Ada Lovelace", Some("Home"), link, 7);
        assert_eq!(mail.to, "bob@example.test");
        assert_eq!(mail.subject, "Ada Lovelace invites you to Home on Bragnan");
        assert!(mail.text.contains(&format!("\n{link}\n")), "{}", mail.text);
        assert!(mail.text.contains("7 days"), "{}", mail.text);
        assert!(!mail.text.contains('{'), "{}", mail.text);

        let mail = email("fr", "bob@example.test", "Ada", None, link, 7);
        assert!(mail.subject.contains("Ada"), "{}", mail.subject);
        assert!(!mail.text.contains('{'), "{}", mail.text);
    }
}

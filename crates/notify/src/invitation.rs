//! The email that carries an invitation's link (B-012), to someone who may never have heard of
//! Bragnan: it says who invites, to what, for how long, and that it can be ignored.

use bragnan_core::Error;
use bragnan_db::{Db, Scope, db_err, sqlx};
use bragnan_vault::Envelope;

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

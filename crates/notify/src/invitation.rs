//! The email that carries an invitation's link (B-012), to someone who may never have heard of
//! Bragnan: it says who invites, to what, for how long, and that it can be ignored.

use crate::email::Email;
use crate::text::{fill, texts};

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

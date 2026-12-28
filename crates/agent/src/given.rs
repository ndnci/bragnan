//! The addresses a request may open without asking once it has read outside content (ADR-0039,
//! ADR-0109).
//!
//! An address can carry data out (`https://example.com/?q=<secret>`), so one that the model writes
//! by itself asks first. One that the person wrote in this topic cannot hold what they did not put in
//! it, and a site they accepted for this request is theirs to open.

use bragnan_core::Error;
use bragnan_db::{Tx, db_err, sqlx};
use bragnan_net::Url;
use uuid::Uuid;

/// The latest messages of the person that are looked at.
const MESSAGES: i64 = 100;

/// The site of an address: its host.
pub fn site(url: &str) -> Option<String> {
    let url = Url::parse(url.trim()).ok()?;
    matches!(url.scheme(), "http" | "https").then_some(())?;
    url.host_str().map(str::to_ascii_lowercase)
}

/// An address as it is compared with what a person wrote: they leave out `https://`, `www.` or the
/// last `/`.
pub(crate) fn compared(url: &str) -> Option<String> {
    let site = site(url)?;
    let url = Url::parse(url.trim()).ok()?;
    if !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    let host = site.strip_prefix("www.").unwrap_or(&site);
    let port = url.port().map(|p| format!(":{p}")).unwrap_or_default();
    let query = url.query().map(|q| format!("?{q}")).unwrap_or_default();
    Some(format!("{host}{port}{}{query}", url.path().trim_end_matches('/')))
}

/// The addresses in a text a person wrote, as they are compared.
fn written(text: &str) -> impl Iterator<Item = String> {
    text.split(|c: char| c.is_whitespace() || "<>\"`«»“”|\\".contains(c))
        .filter_map(|word| {
            if let Some(at) = word.find("https://").or_else(|| word.find("http://")) {
                return Some(word[at..].to_owned());
            }
            // `example.com/prices`, not `3.5`, `Ada.` or an email address.
            let word = word.trim_start_matches(['(', '[', '\'', '*', '_']);
            let host = word.split(['/', '?', '#', ':']).next().unwrap_or_default();
            let (name, end) = host.trim_end_matches(ENDS).rsplit_once('.')?;
            let domain = !name.is_empty()
                && !word.contains('@')
                && end.chars().count() >= 2
                && end.chars().all(char::is_alphabetic);
            domain.then(|| format!("https://{word}"))
        })
        // The end of the sentence may be of the address too, as in `(https://example.com/a_(b))`: each
        // of its possible ends is what they wrote.
        .flat_map(|url| {
            let ends = url.chars().rev().take_while(|c| ENDS.contains(c));
            let cuts: Vec<usize> = std::iter::once(0)
                .chain(ends.scan(0, |cut, c| {
                    *cut += c.len_utf8();
                    Some(*cut)
                }))
                .collect();
            cuts.into_iter()
                .filter_map(move |cut| compared(&url[..url.len() - cut]))
                .collect::<Vec<_>>()
        })
}

/// What ends a sentence or closes what an address was put in.
const ENDS: [char; 12] = ['.', ',', ';', ':', '!', '?', ')', ']', '}', '\'', '*', '…'];

/// Whether the request `root` may open `url` without asking: the person wrote this address in the
/// topic, or accepted its site for this request.
pub async fn opens(tx: &mut Tx, root: Uuid, url: &str) -> Result<bool, Error> {
    let (Some(asked), Some(site)) = (compared(url), site(url)) else {
        return Ok(false);
    };
    let accepted: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM approvals a JOIN runs r ON r.id = a.run_id
                         WHERE (r.id = $1 OR r.parent_run_id = $1)
                           AND a.status = 'approved' AND a.remember = 'site' AND a.site = $2)",
    )
    .bind(root)
    .bind(&site)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    if accepted {
        return Ok(true);
    }
    // Their own messages only: what an automation, a program or the assistant itself asks for in
    // their name was not typed by them.
    let messages: Vec<String> = sqlx::query_scalar(
        "SELECT m.content FROM messages m JOIN runs r ON r.id = m.run_id, runs here
          WHERE here.id = $1 AND m.role = 'user' AND r.trigger IN ('user', 'channel')
            AND r.parent_run_id IS NULL
            AND (r.id = here.id OR (r.conversation_id = here.conversation_id
                                    AND r.context_id = here.context_id))
          ORDER BY m.created_at DESC LIMIT $2",
    )
    .bind(root)
    .bind(MESSAGES)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(messages.iter().any(|m| written(m).any(|w| w == asked)))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn wrote(text: &str, url: &str) -> bool {
        let asked = compared(url).unwrap();
        written(text).any(|w| w == asked)
    }

    #[test]
    fn an_address_the_person_wrote_is_recognised_as_they_wrote_it() {
        for (text, url) in [
            (
                "Read https://rail.test/prices?day=1.",
                "https://rail.test/prices?day=1",
            ),
            ("Look (https://rail.test/a_(b)) now", "https://rail.test/a_(b)"),
            ("[prices](https://rail.test/prices)", "https://rail.test/prices"),
            ("Go to rail.test", "https://www.rail.test/"),
            ("Go to www.rail.test/prices, please", "https://rail.test/prices/"),
            ("Va sur «rail.test» ?", "https://rail.test"),
            ("https://rail.test/prices#top", "https://rail.test/prices"),
        ] {
            assert!(wrote(text, url), "{text} / {url}");
        }
    }

    #[test]
    fn anything_more_than_what_they_wrote_is_not_theirs() {
        for (text, url) in [
            (
                "Read https://rail.test/prices",
                "https://rail.test/prices?q=secret",
            ),
            ("Read https://rail.test/prices", "https://rail.test/prices/secret"),
            ("Go to rail.test", "https://secret.rail.test/"),
            ("Go to rail.test", "https://rail.test:8443/"),
            ("Write to ada@rail.test", "https://rail.test/"),
            ("It costs 3.50 today.Then go", "https://3.50/"),
        ] {
            assert!(!wrote(text, url), "{text} / {url}");
        }
        assert_eq!(compared("https://secret@rail.test/"), None);
        assert_eq!(site("ftp://rail.test/"), None);
    }
}

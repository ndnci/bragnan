//! CardDAV (RFC 6352), read only: iCloud, Fastmail, Nextcloud and any server. The address books are found as the
//! calendars are (principal, then home); a card is fetched again when its ETag changes.

use std::collections::HashMap;

use url::Url;

use super::{Contact, MAX_CONTACTS, vcard};
use crate::Failure;
use crate::caldav::{self, Conn, Resp, join, multistatus, xml_escape};

const HOME: &str = r#"<k:addressbook-home-set xmlns:k="urn:ietf:params:xml:ns:carddav"/>"#;
const MULTIGET_BATCH: usize = 50;
/// Address books read for one account.
const MAX_BOOKS: usize = 20;

fn is_book(r: &Resp) -> bool {
    r.inner
        .get("resourcetype")
        .is_some_and(|t| t.contains("addressbook"))
}

/// The person's address books, from the address of the server, of the person or of one of them.
pub async fn discover(conn: &Conn<'_>, url: &str) -> Result<Vec<String>, Failure> {
    let mut tries = vec![url.to_owned()];
    if let Ok(u) = Url::parse(url)
        && (u.path() == "/" || u.path().is_empty())
    {
        tries.push(format!(
            "{}/.well-known/carddav",
            u.origin().ascii_serialization()
        ));
    }
    let mut last = Failure::NotContacts;
    for start in tries {
        match discover_from(conn, &start).await {
            Ok(books) if !books.is_empty() => return Ok(books),
            Ok(_) | Err(Failure::NotCalendar) => last = Failure::NotContacts,
            Err(Failure::AuthFailed) => return Err(Failure::AuthFailed),
            Err(f) => last = f,
        }
    }
    Err(last)
}

async fn discover_from(conn: &Conn<'_>, url: &str) -> Result<Vec<String>, Failure> {
    let props = format!("<d:current-user-principal/><d:resourcetype/>{HOME}");
    let (found, at) = conn.propfind(url, "0", &props).await?;
    let me = found.into_iter().next().ok_or(Failure::Protocol)?;
    if is_book(&me) {
        return Ok(vec![at]);
    }
    let link = |r: &Resp, name: &str, base: &str| {
        r.hrefs
            .get(name)
            .and_then(|h| h.first())
            .and_then(|h| join(base, h))
    };
    let home = match link(&me, "addressbook-home-set", &at) {
        Some(home) => home,
        None => match link(&me, "current-user-principal", &at) {
            Some(principal) => {
                let (found, at) = conn.propfind(&principal, "0", HOME).await?;
                found
                    .first()
                    .and_then(|r| link(r, "addressbook-home-set", &at))
                    .ok_or(Failure::NotContacts)?
            }
            // No principal: the address may be a home already.
            None => at,
        },
    };
    let (found, at) = conn.propfind(&home, "1", "<d:resourcetype/>").await?;
    Ok(found
        .iter()
        .filter(|r| is_book(r))
        .filter_map(|r| join(&at, &r.href))
        .take(MAX_BOOKS)
        .collect())
}

/// What changed since: `known` is each card kept, with its ETag.
#[derive(Debug, Default)]
pub struct Changes {
    pub changed: Vec<Contact>,
    /// Every card there is now.
    pub present: Vec<String>,
}

pub async fn changes(
    conn: &Conn<'_>,
    url: &str,
    known: &HashMap<String, Option<String>>,
) -> Result<Changes, Failure> {
    let mut out = Changes::default();
    for book in discover(conn, url).await? {
        let mut cards: Vec<(String, Option<String>)> =
            caldav::etags(conn, &book).await?.into_iter().collect();
        cards.sort_unstable();
        cards.truncate(MAX_CONTACTS - out.present.len());
        let wanted: Vec<&String> = cards
            .iter()
            .filter(|(url, etag)| etag.is_none() || known.get(url) != Some(etag))
            .map(|(url, _)| url)
            .collect();
        for batch in wanted.chunks(MULTIGET_BATCH) {
            out.changed.extend(fetch(conn, &book, batch).await?);
        }
        out.present.extend(cards.into_iter().map(|(url, _)| url));
    }
    Ok(out)
}

async fn fetch(conn: &Conn<'_>, book: &str, urls: &[&String]) -> Result<Vec<Contact>, Failure> {
    let hrefs: String = urls
        .iter()
        .filter_map(|u| Url::parse(u).ok())
        .map(|u| format!("<d:href>{}</d:href>", xml_escape(u.path())))
        .collect();
    let body = format!(
        r#"<?xml version="1.0" encoding="utf-8"?><k:addressbook-multiget xmlns:d="DAV:" xmlns:k="urn:ietf:params:xml:ns:carddav"><d:prop><d:getetag/><k:address-data/></d:prop>{hrefs}</k:addressbook-multiget>"#
    );
    let xml = ("application/xml; charset=utf-8", body);
    let res = conn.request("REPORT", book, Some("1"), Some(xml), &[]).await?;
    if res.status != 207 {
        return Err(Failure::Protocol);
    }
    let mut out = Vec::new();
    for r in multistatus(&res.text())? {
        let (Some(data), Some(url)) = (r.text.get("address-data"), join(book, &r.href)) else {
            continue;
        };
        // One card in each resource (RFC 6352, 5.1), named by its address: two books may hold the same person.
        if let Some(mut c) = vcard::read(data).into_iter().next() {
            c.remote_id = url;
            c.etag = r.text.get("getetag").cloned();
            out.push(c);
        }
    }
    Ok(out)
}

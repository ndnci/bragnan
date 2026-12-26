//! Google Contacts through the People API v1, read only (`contacts.readonly`).
//!
//! <https://developers.google.com/people/api/rest/v1/people.connections/list>

use bragnan_net::reqwest::Method;
use serde_json::Value;

use super::{Birthday, Contact, MAX_CONTACTS, Way};
use crate::http::{self, Request};
use crate::{Failure, Settings};

const FIELDS: &str = "names,nicknames,emailAddresses,phoneNumbers,organizations,birthdays,addresses";

async fn get(s: &Settings, token: &str, url: &str) -> Result<Value, Failure> {
    let req = Request::new(Method::GET, url)
        .header("authorization", format!("Bearer {token}"))
        .limit(16 * 1024 * 1024);
    let res = http::send(s, req).await?;
    match res.status {
        200..=299 => res.json(),
        401 => Err(Failure::NeedsSignIn),
        // The People API is not turned on in the project of the instance, or the person took the right back.
        403 | 404 => Err(Failure::Refused),
        _ => Err(Failure::Unreachable),
    }
}

/// Whether the service gives the contacts of this sign-in.
pub async fn reachable(s: &Settings, token: &str) -> Result<(), Failure> {
    let url = format!(
        "{}/v1/people/me/connections?pageSize=1&personFields=names",
        s.google_people_api
    );
    get(s, token, &url).await.map(drop)
}

/// Every contact of the person.
pub async fn contacts(s: &Settings, token: &str) -> Result<Vec<Contact>, Failure> {
    let mut out = Vec::new();
    let mut page: Option<String> = None;
    // A thousand on each page.
    for _ in 0..=MAX_CONTACTS / 1000 {
        let mut url = format!(
            "{}/v1/people/me/connections?pageSize=1000&personFields={FIELDS}",
            s.google_people_api
        );
        if let Some(p) = &page {
            url.push_str("&pageToken=");
            url.extend(url::form_urlencoded::byte_serialize(p.as_bytes()));
        }
        let v = get(s, token, &url).await?;
        out.extend(
            v["connections"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(contact),
        );
        page = v["nextPageToken"].as_str().map(str::to_owned);
        if page.is_none() || out.len() >= MAX_CONTACTS {
            break;
        }
    }
    out.truncate(MAX_CONTACTS);
    Ok(out)
}

/// The one marked as the main one, or the first.
fn main_of(v: &Value) -> Option<&Value> {
    let all = v.as_array()?;
    all.iter()
        .find(|x| x["metadata"]["primary"].as_bool() == Some(true))
        .or_else(|| all.first())
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::to_owned)
}

fn ways(v: &Value) -> Vec<Way> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| {
            Some(Way {
                value: text(&x["value"])?,
                label: text(&x["type"]),
            })
        })
        .collect()
}

fn contact(v: &Value) -> Option<Contact> {
    let none = Value::Null;
    let name = main_of(&v["names"]).unwrap_or(&none);
    let work = main_of(&v["organizations"]).unwrap_or(&none);
    let born = &main_of(&v["birthdays"]).unwrap_or(&none)["date"];
    let number = |k: &str| born[k].as_i64().and_then(|n| i16::try_from(n).ok());
    Contact {
        remote_id: text(&v["resourceName"])?,
        etag: text(&v["etag"]),
        name: text(&name["displayName"]).unwrap_or_default(),
        first_name: text(&name["givenName"]),
        last_name: text(&name["familyName"]),
        nickname: main_of(&v["nicknames"]).and_then(|n| text(&n["value"])),
        organization: text(&work["name"]),
        job: text(&work["title"]),
        emails: ways(&v["emailAddresses"]),
        phones: ways(&v["phoneNumbers"]),
        birthday: number("day")
            .zip(number("month"))
            .and_then(|(d, m)| Birthday::new(d, m, number("year"))),
        address: main_of(&v["addresses"]).and_then(|a| text(&a["formattedValue"])),
    }
    .clean()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_connection_becomes_a_contact() {
        let c = contact(&json!({
            "resourceName": "people/c1", "etag": "%1",
            "names": [
                { "displayName": "Other", "metadata": {} },
                { "displayName": "Zoé Moreau", "givenName": "Zoé", "familyName": "Moreau", "metadata": { "primary": true } }
            ],
            "emailAddresses": [{ "value": "zoe@example.test", "type": "home" }],
            "phoneNumbers": [{ "value": "06 12 34 56 78", "type": "mobile" }],
            "organizations": [{ "name": "Harbour", "title": "Captain" }],
            "birthdays": [{ "date": { "month": 4, "day": 12 } }],
            "addresses": [{ "formattedValue": "1 rue du Port\n13002 Marseille" }]
        }))
        .unwrap();
        assert_eq!(
            (c.name.as_str(), c.job.as_deref()),
            ("Zoé Moreau", Some("Captain"))
        );
        assert_eq!(c.birthday, Birthday::new(12, 4, None));
        assert_eq!(c.address.as_deref(), Some("1 rue du Port 13002 Marseille"));
        assert_eq!(c.phones[0].label.as_deref(), Some("mobile"));
        assert!(
            contact(&json!({ "resourceName": "people/c2" })).is_none(),
            "nobody"
        );
    }
}

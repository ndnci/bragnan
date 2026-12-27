//! Outlook contacts through Microsoft Graph v1.0, read only (`Contacts.Read`): those of the main folder.
//!
//! <https://learn.microsoft.com/en-us/graph/api/user-list-contacts>

use bragnan_net::reqwest::Method;
use serde_json::Value;

use super::{Birthday, Contact, MAX_CONTACTS, Way};
use crate::http::{self, Request};
use crate::{Failure, Settings};

const FIELDS: &str = "id,displayName,givenName,surname,nickName,companyName,jobTitle,emailAddresses,mobilePhone,\
                      homePhones,businessPhones,birthday,homeAddress,businessAddress";
const PAGE: usize = 200;

async fn get(s: &Settings, token: &str, url: &str) -> Result<Value, Failure> {
    let req = Request::new(Method::GET, url).header("authorization", format!("Bearer {token}"));
    let res = http::send(s, req).await?;
    match res.status {
        200..=299 => res.json(),
        401 => Err(Failure::NeedsSignIn),
        403 | 404 => Err(Failure::Refused),
        _ => Err(Failure::Unreachable),
    }
}

/// Whether the service gives the contacts of this sign-in.
pub async fn reachable(s: &Settings, token: &str) -> Result<(), Failure> {
    get(
        s,
        token,
        &format!("{}/v1.0/me/contacts?$top=1&$select=id", s.graph_api),
    )
    .await
    .map(drop)
}

/// Every contact of the person.
pub async fn contacts(s: &Settings, token: &str) -> Result<Vec<Contact>, Failure> {
    let mut out = Vec::new();
    let mut url = format!("{}/v1.0/me/contacts?$top={PAGE}&$select={FIELDS}", s.graph_api);
    for _ in 0..=MAX_CONTACTS / PAGE {
        let v = get(s, token, &url).await?;
        out.extend(v["value"].as_array().into_iter().flatten().filter_map(contact));
        match v["@odata.nextLink"].as_str() {
            // It must stay at the service: the token goes with it.
            Some(next) if next.starts_with(&format!("{}/", s.graph_api)) && out.len() < MAX_CONTACTS => {
                url = next.to_owned();
            }
            _ => break,
        }
    }
    out.truncate(MAX_CONTACTS);
    Ok(out)
}

fn text(v: &Value) -> Option<String> {
    v.as_str().filter(|s| !s.trim().is_empty()).map(str::to_owned)
}

fn address(v: &Value) -> Option<String> {
    let parts: Vec<String> = ["street", "postalCode", "city", "state", "countryOrRegion"]
        .iter()
        .filter_map(|k| text(&v[*k]))
        .collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// `1985-04-12T11:59:00Z`: the day in it.
fn birthday(v: &Value) -> Option<Birthday> {
    let day = v.as_str()?.split('T').next()?;
    let mut n = day.split('-').map(|x| x.parse::<i16>().ok());
    let (y, m, d) = (n.next()??, n.next()??, n.next()??);
    Birthday::new(d, m, Some(y))
}

fn contact(v: &Value) -> Option<Contact> {
    let numbers = |key: &str, label: &str| -> Vec<Way> {
        let one = v[key].as_str().into_iter();
        let many = v[key].as_array().into_iter().flatten().filter_map(Value::as_str);
        one.chain(many)
            .map(|n| Way {
                value: n.to_owned(),
                label: Some(label.to_owned()),
            })
            .collect()
    };
    Contact {
        remote_id: text(&v["id"])?,
        etag: text(&v["@odata.etag"]),
        name: text(&v["displayName"]).unwrap_or_default(),
        first_name: text(&v["givenName"]),
        last_name: text(&v["surname"]),
        nickname: text(&v["nickName"]),
        organization: text(&v["companyName"]),
        job: text(&v["jobTitle"]),
        emails: v["emailAddresses"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|e| {
                Some(Way {
                    value: text(&e["address"])?,
                    label: None,
                })
            })
            .collect(),
        phones: [
            numbers("mobilePhone", "mobile"),
            numbers("homePhones", "home"),
            numbers("businessPhones", "work"),
        ]
        .concat(),
        birthday: birthday(&v["birthday"]),
        address: address(&v["homeAddress"]).or_else(|| address(&v["businessAddress"])),
    }
    .clean()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_outlook_contact_becomes_a_contact() {
        let c = contact(&json!({
            "id": "AAMk", "@odata.etag": "W/\"1\"", "displayName": "Zoé Moreau", "givenName": "Zoé", "surname": "Moreau",
            "nickName": "", "companyName": "Harbour", "mobilePhone": "0612345678", "homePhones": [], "businessPhones": ["0123456789"],
            "emailAddresses": [{ "name": "Zoé", "address": "zoe@example.test" }], "birthday": "1604-04-12T11:59:00Z",
            "homeAddress": {}, "businessAddress": { "street": "1 rue du Port", "city": "Marseille" }
        }))
        .unwrap();
        assert_eq!(c.nickname, None);
        let phones: Vec<_> = c.phones.iter().map(|p| p.label.as_deref().unwrap()).collect();
        assert_eq!(phones, ["mobile", "work"]);
        assert_eq!(c.birthday, Birthday::new(12, 4, None));
        assert_eq!(c.address.as_deref(), Some("1 rue du Port, Marseille"));
    }
}

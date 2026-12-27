// cspell:ignore CLAV CLBD CRDT DBIT ITAV ITBD OPBD PDNG RJCT Wwpb XPCD
//! Enable Banking (<https://enablebanking.com/docs/api/reference/>): the banks of the European Economic Area. Each person makes
//! their own key on its site, which reads the accounts they linked to it there, and says yes at their bank; the permission
//! lasts a few months.

use bragnan_net::reqwest::Method;
use bragnan_vault::rs256;
use serde::Deserialize;
use serde_json::{Value, json};
use time::format_description::well_known::{Iso8601, Rfc3339};
use time::{Date, Duration, OffsetDateTime};
use zeroize::Zeroizing;

use crate::{
    Amount, Failure, Line, MAX_ACCOUNTS, MAX_LINES, Settings, currency, ending, http, name_lines, text,
};

/// The person makes their key there.
pub const SITE: &str = "https://enablebanking.com/cp/applications";

/// Pages of lines read for one account at most.
const MAX_PAGES: usize = 100;

/// The key of a person: it signs every request.
pub struct Key {
    pub application_id: String,
    pub pem: Zeroizing<String>,
}

impl Key {
    fn token(&self) -> Result<Zeroizing<String>, Failure> {
        let now = OffsetDateTime::now_utc().unix_timestamp();
        rs256::token(
            &self.pem,
            &json!({ "typ": "JWT", "alg": "RS256", "kid": self.application_id }),
            &json!({ "iss": "enablebanking.com", "aud": "api.enablebanking.com", "iat": now, "exp": now + 3600 }),
        )
        .ok_or(Failure::AuthFailed)
    }
}

/// What an error of the service means here.
fn problem(status: u16, body: &Value) -> Failure {
    match body["error"].as_str().unwrap_or_default() {
        "EXPIRED_SESSION"
        | "REVOKED_SESSION"
        | "CLOSED_SESSION"
        | "WRONG_SESSION_STATUS"
        | "SESSION_DOES_NOT_EXIST"
        | "EXPIRED_AUTHORIZATION_CODE"
        | "WRONG_AUTHORIZATION_CODE"
        | "ALREADY_AUTHORIZED" => Failure::NeedsSignIn,
        "ASPSP_PSU_ACTION_REQUIRED" => Failure::ActionNeeded,
        "ASPSP_RATE_LIMIT_EXCEEDED" => Failure::Busy,
        "ASPSP_ERROR" | "ASPSP_TIMEOUT" => Failure::Unreachable,
        "REDIRECT_URI_NOT_ALLOWED" => Failure::RedirectMissing,
        "NO_ACCOUNTS_ADDED" => Failure::NoAccounts,
        "ACCESS_DENIED" => Failure::Refused,
        _ => match status {
            401 | 403 => Failure::AuthFailed,
            429 => Failure::Busy,
            500.. => Failure::Unreachable,
            _ => Failure::Protocol,
        },
    }
}

async fn call(
    settings: &Settings,
    key: &Key,
    method: Method,
    path: &str,
    query: &[(&str, &str)],
    body: Option<Value>,
) -> Result<Value, Failure> {
    let mut url =
        url::Url::parse(&format!("{}{path}", settings.enable_api)).map_err(|_| Failure::NotAllowed)?;
    if !query.is_empty() {
        url.query_pairs_mut().extend_pairs(query);
    }
    let token = key.token()?;
    let res = http::send(settings, method, url.as_str(), |b| {
        let b = b.bearer_auth(token.as_str());
        match body {
            Some(body) => b
                .header("content-type", "application/json")
                .body(body.to_string()),
            None => b,
        }
    })
    .await?;
    let ok = res.ok();
    let said = res.json();
    if ok {
        said
    } else {
        Err(problem(res.status, &said.unwrap_or_default()))
    }
}

/// What a key may do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Application {
    pub countries: Vec<String>,
}

#[derive(Deserialize)]
struct RawApplication {
    #[serde(default)]
    active: bool,
    #[serde(default)]
    redirect_urls: Vec<String>,
    #[serde(default)]
    countries: Vec<String>,
}

/// Tries a key: it answers, it is active, and it knows `redirect`, the address where banks send the person back.
pub async fn application(settings: &Settings, key: &Key, redirect: &str) -> Result<Application, Failure> {
    let said = call(settings, key, Method::GET, "/application", &[], None).await?;
    let a: RawApplication = serde_json::from_value(said).map_err(|_| Failure::Protocol)?;
    if !a.active {
        return Err(Failure::NotActive);
    }
    if !a.redirect_urls.iter().any(|u| u == redirect) {
        return Err(Failure::RedirectMissing);
    }
    Ok(Application {
        countries: a
            .countries
            .iter()
            .filter_map(|c| bragnan_core::reference::country(c))
            .collect(),
    })
}

/// A bank to choose. It has no other name than this one and its country.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bank {
    pub name: String,
    pub country: String,
    /// The longest a permission lasts there.
    pub longest: Duration,
}

pub async fn banks(settings: &Settings, key: &Key, country: &str) -> Result<Vec<Bank>, Failure> {
    #[derive(Deserialize)]
    struct Raw {
        name: String,
        country: String,
        maximum_consent_validity: Option<i64>,
    }
    let query = [("country", country), ("psu_type", "personal"), ("service", "AIS")];
    let mut said = call(settings, key, Method::GET, "/aspsps", &query, None).await?;
    let raw: Vec<Raw> = serde_json::from_value(said["aspsps"].take()).map_err(|_| Failure::Protocol)?;
    let mut banks: Vec<Bank> = raw
        .into_iter()
        .filter(|b| !b.name.is_empty() && b.name.len() <= 200)
        .map(|b| Bank {
            name: b.name,
            country: b.country,
            longest: Duration::seconds(b.maximum_consent_validity.unwrap_or(90 * 86_400)),
        })
        .collect();
    banks.sort_by_key(|b| b.name.to_lowercase());
    banks.dedup_by(|a, b| a.name == b.name);
    Ok(banks)
}

/// Asks for the permission to read the accounts of a bank: gives the address where the person says yes.
pub async fn begin(
    settings: &Settings,
    key: &Key,
    bank: &Bank,
    redirect: &str,
    state: &str,
    language: &str,
) -> Result<String, Failure> {
    // A little less than the longest: the clocks of a bank and of a server differ.
    let until = OffsetDateTime::now_utc() + bank.longest - Duration::minutes(10);
    let until = until
        .replace_nanosecond(0)
        .unwrap_or(until)
        .format(&Rfc3339)
        .map_err(|_| Failure::Protocol)?;
    let body = json!({
        "access": { "valid_until": until, "balances": true, "transactions": true },
        "aspsp": { "name": bank.name, "country": bank.country },
        "state": state,
        "redirect_url": redirect,
        "psu_type": "personal",
        "language": language,
    });
    let said = call(settings, key, Method::POST, "/auth", &[], Some(body)).await?;
    let url = said["url"].as_str().ok_or(Failure::Protocol)?;
    // The browser of the person goes there: an address of the web, and nothing else.
    match url::Url::parse(url) {
        Ok(u) if matches!(u.scheme(), "https" | "http") => Ok(url.to_owned()),
        _ => Err(Failure::Protocol),
    }
}

/// A permission that a person gave.
#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    pub id: String,
    pub until: Option<OffsetDateTime>,
    pub accounts: Vec<Account>,
}

/// An account of a session, without its lines.
#[derive(Debug, Clone, PartialEq)]
pub struct Account {
    /// What it is called for as long as the session lasts.
    pub handle: String,
    /// The same from one session to the next.
    pub remote_id: String,
    pub name: String,
    pub ending: Option<String>,
    pub currency: String,
}

/// Exchanges the code the bank sent the person back with. It works once.
pub async fn session(settings: &Settings, key: &Key, code: &str) -> Result<Session, Failure> {
    let body = json!({ "code": code });
    let said = call(settings, key, Method::POST, "/sessions", &[], Some(body)).await?;
    session_of(&said)
}

fn session_of(said: &Value) -> Result<Session, Failure> {
    let id = said["session_id"].as_str().ok_or(Failure::Protocol)?;
    let accounts: Vec<Account> = said["accounts"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .take(MAX_ACCOUNTS)
        .filter_map(|a| {
            // Without a handle, the bank gives nothing of it.
            let handle = a["uid"].as_str()?.to_owned();
            let currency = currency(a["currency"].as_str().unwrap_or("EUR"))?;
            let number = a["account_id"]["iban"]
                .as_str()
                .or(a["account_id"]["other"]["identification"].as_str());
            let name = ["details", "name", "product"]
                .iter()
                .find_map(|k| text(a[*k].as_str()?, 120));
            Some(Account {
                remote_id: text(a["identification_hash"].as_str().unwrap_or(&handle), 300)?,
                name: name.unwrap_or_else(|| currency.clone()),
                ending: number.and_then(ending),
                handle,
                currency,
            })
        })
        .collect();
    if accounts.is_empty() {
        return Err(Failure::NoAccounts);
    }
    Ok(Session {
        id: id.to_owned(),
        until: said["access"]["valid_until"]
            .as_str()
            .and_then(|u| OffsetDateTime::parse(u, &Rfc3339).ok()),
        accounts,
    })
}

/// Ends a permission, also at the bank when it can be.
pub async fn close(settings: &Settings, key: &Key, session: &str) -> Result<(), Failure> {
    let path = format!("/sessions/{}", segment(session)?);
    call(settings, key, Method::DELETE, &path, &[], None)
        .await
        .map(drop)
}

/// A part of an address that the service itself gave: nothing that leads elsewhere.
fn segment(s: &str) -> Result<&str, Failure> {
    let plain = !s.is_empty() && s.len() <= 200 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    plain.then_some(s).ok_or(Failure::Protocol)
}

pub async fn balance(
    settings: &Settings,
    key: &Key,
    handle: &str,
) -> Result<Option<(Amount, Option<Date>)>, Failure> {
    let path = format!("/accounts/{}/balances", segment(handle)?);
    let said = call(settings, key, Method::GET, &path, &[], None).await?;
    Ok(best_balance(&said))
}

/// A bank gives several: what is there now comes first, then what was booked last.
fn best_balance(said: &Value) -> Option<(Amount, Option<Date>)> {
    const ORDER: [&str; 6] = ["CLAV", "ITAV", "ITBD", "CLBD", "XPCD", "OPBD"];
    let all = said["balances"].as_array()?;
    let rank = |b: &&Value| {
        let kind = b["balance_type"].as_str().unwrap_or_default();
        ORDER.iter().position(|o| *o == kind).unwrap_or(ORDER.len())
    };
    let b = all.iter().min_by_key(rank)?;
    let amount = Amount::parse(b["balance_amount"]["amount"].as_str()?)?;
    Some((amount, b["reference_date"].as_str().and_then(date)))
}

fn date(s: &str) -> Option<Date> {
    Date::parse(s.get(..10)?, &Iso8601::DATE).ok()
}

/// The lines since `from`, or all that the bank gives: right after the person said yes, that is a year or more.
pub async fn lines(
    settings: &Settings,
    key: &Key,
    handle: &str,
    from: Option<Date>,
) -> Result<Vec<Line>, Failure> {
    let path = format!("/accounts/{}/transactions", segment(handle)?);
    let from = from.map(|d| d.to_string());
    let mut lines = Vec::new();
    let mut next: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let mut query: Vec<(&str, &str)> = match &from {
            Some(d) => vec![("date_from", d)],
            None => vec![("strategy", "longest")],
        };
        if let Some(n) = &next {
            query.push(("continuation_key", n));
        }
        let said = call(settings, key, Method::GET, &path, &query, None).await?;
        let page = said["transactions"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        lines.extend(page.iter().filter_map(line));
        next = said["continuation_key"]
            .as_str()
            .filter(|k| !k.is_empty())
            .map(str::to_owned);
        if next.is_none() || lines.len() >= MAX_LINES {
            break;
        }
    }
    lines.truncate(MAX_LINES);
    name_lines(&mut lines);
    Ok(lines)
}

fn line(t: &Value) -> Option<Line> {
    let pending = match t["status"].as_str()? {
        "BOOK" => false,
        "PDNG" | "HOLD" => true,
        // Refused, cancelled or only planned: no money moved.
        _ => return None,
    };
    let out = t["credit_debit_indicator"].as_str()? == "DBIT";
    let amount = Amount::parse(t["transaction_amount"]["amount"].as_str()?)?;
    let day = ["booking_date", "value_date", "transaction_date"]
        .iter()
        .find_map(|k| date(t[*k].as_str()?))?;
    // The other side: who received it when it went out, who sent it when it came in.
    let other = if out { &t["creditor"] } else { &t["debtor"] };
    let what = t["remittance_information"]
        .as_array()
        .map(|all| all.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "))
        .or_else(|| {
            t["bank_transaction_code"]["description"]
                .as_str()
                .map(str::to_owned)
        });
    Some(Line {
        // `transaction_id` changes from one answer to the next.
        remote_id: t["entry_reference"]
            .as_str()
            .filter(|_| !pending)
            .and_then(|r| text(r, 300))
            .unwrap_or_default(),
        day,
        amount: if out { amount.out() } else { amount },
        pending,
        who: other["name"].as_str().and_then(|n| text(n, 200)),
        what: what.and_then(|w| text(&w, 500)),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn lines_have_the_sign_and_the_other_side() {
        let t = |v: Value| line(&v);
        let paid = t(json!({
            "entry_reference": "5561990681", "transaction_amount": { "currency": "EUR", "amount": "1.23" },
            "credit_debit_indicator": "DBIT", "status": "BOOK", "booking_date": "2020-01-03",
            "creditor": { "name": "Bakery" }, "debtor": { "name": "Me" }, "remittance_information": ["Bread", "and milk"]
        }))
        .unwrap();
        assert_eq!(paid.amount.as_str(), "-1.23");
        assert_eq!(paid.who.as_deref(), Some("Bakery"));
        assert_eq!(paid.what.as_deref(), Some("Bread and milk"));
        assert_eq!(paid.remote_id, "5561990681");
        // Only what the service must give.
        let least = t(json!({
            "transaction_amount": { "currency": "EUR", "amount": "5" }, "credit_debit_indicator": "CRDT",
            "status": "PDNG", "value_date": "2020-01-02", "creditor": null
        }))
        .unwrap();
        assert!(least.pending && least.remote_id.is_empty() && least.who.is_none());
        assert_eq!(least.amount.as_str(), "5");
        assert_eq!(
            t(
                json!({ "status": "RJCT", "credit_debit_indicator": "DBIT", "value_date": "2020-01-02",
                      "transaction_amount": { "amount": "5" } })
            ),
            None
        );
    }

    #[test]
    fn a_session_says_its_accounts_without_their_number() {
        let s = session_of(&json!({
            "session_id": "a-b", "access": { "valid_until": "2027-06-20T00:00:00+00:00" },
            "accounts": [
                { "uid": "07cc67f4", "identification_hash": "WwpbC", "account_id": { "iban": "FI0412345600000785" },
                  "name": "Me", "details": "Current account", "currency": "EUR" },
                { "identification_hash": "no handle", "currency": "EUR" }
            ]
        }))
        .unwrap();
        assert_eq!(s.accounts.len(), 1);
        let a = &s.accounts[0];
        assert_eq!(
            (a.name.as_str(), a.ending.as_deref()),
            ("Current account", Some("0785"))
        );
        assert!(s.until.is_some());
        assert_eq!(
            session_of(&json!({ "session_id": "a", "accounts": [] })),
            Err(Failure::NoAccounts)
        );
    }

    #[test]
    fn what_is_there_now_is_the_balance() {
        let b = json!({ "balances": [
            { "balance_type": "OPBD", "balance_amount": { "amount": "1" } },
            { "balance_type": "CLBD", "balance_amount": { "amount": "3.10" }, "reference_date": "2026-05-04" }
        ] });
        let (amount, day) = best_balance(&b).unwrap();
        assert_eq!(amount.as_str(), "3.1");
        assert_eq!(day.unwrap().to_string(), "2026-05-04");
        assert_eq!(best_balance(&json!({ "balances": [] })), None);
    }

    #[test]
    fn an_error_says_what_to_do() {
        let p = |status, error: &str| problem(status, &json!({ "error": error }));
        assert_eq!(p(401, "EXPIRED_SESSION"), Failure::NeedsSignIn);
        assert_eq!(p(429, "ASPSP_RATE_LIMIT_EXCEEDED"), Failure::Busy);
        assert_eq!(p(400, "ASPSP_ERROR"), Failure::Unreachable);
        assert_eq!(p(401, "WHATEVER"), Failure::AuthFailed);
        assert!(segment("../application").is_err());
    }
}

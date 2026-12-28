// cspell:ignore FISHIN Fishin demoorg errlist
//! SimpleFIN Bridge (<https://www.simplefin.org/protocol.html>): the person connects their banks on its site and pastes a setup
//! token here. The token is an address that answers once with the address to read from, which holds its own password.

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE};
use bragnan_net::reqwest::Method;
use serde::Deserialize;
use time::{Date, Duration, OffsetDateTime};
use url::Url;
use zeroize::Zeroizing;

use crate::{
    Amount, Failure, Line, MAX_ACCOUNTS, MAX_LINES, Seen, SeenAccount, Settings, currency, http, text,
};

/// The most that one request may ask for.
pub const LONGEST: Duration = Duration::days(89);

/// The person makes a token there.
pub const SITE: &str = "https://bridge.simplefin.org/simplefin/create";

/// A token is an address that anybody may have written: only those of the service are called.
fn allowed(settings: &Settings, raw: &str) -> Result<Url, Failure> {
    let url = Url::parse(raw.trim()).map_err(|_| Failure::TokenUsed)?;
    if settings
        .private_origins
        .contains(&url.origin().ascii_serialization())
    {
        return Ok(url);
    }
    let known = url
        .host_str()
        .is_some_and(|h| settings.simplefin_hosts.iter().any(|k| k == h));
    if url.scheme() != "https" || !known || url.port().is_some() {
        return Err(Failure::NotAllowed);
    }
    Ok(url)
}

/// Exchanges a setup token, which works once, for the address that is read from then on. That address is a secret.
pub async fn claim(settings: &Settings, token: &str) -> Result<Zeroizing<String>, Failure> {
    let token: String = token.chars().filter(|c| !c.is_whitespace()).collect();
    let decoded = STANDARD
        .decode(&token)
        .or_else(|_| URL_SAFE.decode(&token))
        .map_err(|_| Failure::TokenUsed)?;
    let decoded = String::from_utf8(decoded).map_err(|_| Failure::TokenUsed)?;
    let claim = allowed(settings, &decoded)?;
    let res = http::send(settings, Method::POST, claim.as_str(), |b| {
        b.header("content-length", "0")
    })
    .await?;
    if res.status == 403 {
        return Err(Failure::TokenUsed);
    }
    if !res.ok() {
        return Err(Failure::Protocol);
    }
    let access = Zeroizing::new(String::from_utf8(res.body).map_err(|_| Failure::Protocol)?);
    let url = allowed(settings, &access).map_err(|_| Failure::Protocol)?;
    if url.password().is_none() {
        return Err(Failure::Protocol);
    }
    Ok(Zeroizing::new(access.trim().to_owned()))
}

#[derive(Deserialize)]
struct Answer {
    #[serde(default)]
    errlist: Vec<Problem>,
    #[serde(default)]
    connections: Vec<Connection>,
    #[serde(default)]
    accounts: Vec<Account>,
}

#[derive(Deserialize)]
struct Problem {
    #[serde(default)]
    code: String,
}

#[derive(Deserialize)]
struct Connection {
    conn_id: String,
    org_name: Option<String>,
    name: Option<String>,
}

#[derive(Deserialize)]
struct Account {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    conn_id: String,
    #[serde(default)]
    currency: String,
    balance: Option<String>,
    #[serde(rename = "balance-date")]
    balance_date: Option<i64>,
    #[serde(default)]
    transactions: Vec<Transaction>,
}

#[derive(Deserialize)]
struct Transaction {
    id: String,
    #[serde(default)]
    posted: i64,
    transacted_at: Option<i64>,
    amount: String,
    description: Option<String>,
    payee: Option<String>,
    memo: Option<String>,
    #[serde(default)]
    pending: bool,
}

fn day(seconds: i64) -> Option<Date> {
    (seconds > 0)
        .then(|| OffsetDateTime::from_unix_timestamp(seconds).ok())
        .flatten()
        .map(OffsetDateTime::date)
}

/// What the accounts have, with their lines since `from`.
pub async fn read(settings: &Settings, access: &str, from: Date) -> Result<Seen, Failure> {
    let mut url = allowed(settings, access)?;
    let user = url.username().to_owned();
    let password = Zeroizing::new(url.password().unwrap_or_default().to_owned());
    // The password goes in its header, never in an address.
    let plain = |s: &str| percent(s).map(Zeroizing::new).ok_or(Failure::Protocol);
    let (user, password) = (plain(&user)?, plain(&password)?);
    let _ = url.set_username("");
    let _ = url.set_password(None);
    let start = from.midnight().assume_utc().unix_timestamp();
    let address = format!(
        "{}/accounts?version=2&pending=1&start-date={start}",
        url.as_str().trim_end_matches('/')
    );
    let res = http::send(settings, Method::GET, &address, |b| {
        b.basic_auth(user.as_str(), Some(password.as_str()))
    })
    .await?;
    match res.status {
        402 => return Err(Failure::Unpaid),
        401 | 403 => return Err(Failure::AuthFailed),
        429 => return Err(Failure::Busy),
        500.. => return Err(Failure::Unreachable),
        _ if !res.ok() => return Err(Failure::Protocol),
        _ => {}
    }
    let answer: Answer = serde_json::from_value(res.json()?).map_err(|_| Failure::Protocol)?;
    seen(answer)
}

/// `%40` as `@`: an address writes some characters of a password this way.
fn percent(s: &str) -> Option<String> {
    let mut out = Vec::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = s.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn seen(answer: Answer) -> Result<Seen, Failure> {
    let has = |code: &str| answer.errlist.iter().any(|p| p.code == code);
    if has("gen.auth") {
        return Err(Failure::AuthFailed);
    }
    let one_needs_sign_in = has("con.auth");
    if answer.accounts.is_empty() {
        return Err(if one_needs_sign_in {
            Failure::NeedsSignIn
        } else {
            Failure::NoAccounts
        });
    }
    let bank = |id: &str| {
        let c = answer.connections.iter().find(|c| c.conn_id == id)?;
        text(c.org_name.as_deref().or(c.name.as_deref())?, 120)
    };
    let accounts = answer
        .accounts
        .iter()
        .take(MAX_ACCOUNTS)
        .filter_map(|a| {
            // Points and other units of a bank's own are no money.
            let currency = currency(&a.currency)?;
            Some(SeenAccount {
                remote_id: text(&format!("{}/{}", a.conn_id, a.id), 300)?,
                handle: None,
                bank: bank(&a.conn_id),
                name: text(&a.name, 120).unwrap_or_else(|| currency.clone()),
                ending: None,
                currency,
                balance: a.balance.as_deref().and_then(Amount::parse),
                balance_on: a.balance_date.and_then(day),
                lines: a.transactions.iter().take(MAX_LINES).filter_map(line).collect(),
            })
        })
        .collect();
    Ok(Seen {
        accounts,
        one_needs_sign_in,
    })
}

fn line(t: &Transaction) -> Option<Line> {
    let posted = day(t.posted);
    let who = t.payee.as_deref().and_then(|p| text(p, 200));
    let what = t
        .description
        .as_deref()
        .or(t.memo.as_deref())
        .and_then(|d| text(d, 500));
    Some(Line {
        remote_id: text(&t.id, 300)?,
        day: posted.or_else(|| t.transacted_at.and_then(day))?,
        amount: Amount::parse(&t.amount)?,
        pending: t.pending || posted.is_none(),
        what: what.filter(|w| who.as_ref() != Some(w)),
        who,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// What the demonstration of the Bridge answered on 2026-12-26, shortened.
    const DEMO: &str = r#"{"errlist":[],
        "connections":[{"conn_id":"CON-DEMO","name":"SimpleFIN Demo","org_id":"simplefin.demoorg","org_name":"SimpleFIN Bridge","org_url":"https://beta-bridge.simplefin.org"}],
        "accounts":[
          {"id":"Demo Savings","name":"SimpleFIN Savings","conn_id":"CON-DEMO","currency":"USD","balance":"113845.51","available-balance":"113845.51","balance-date":1798329600,
           "transactions":[
             {"id":"1798272000","posted":1798272000,"transacted_at":1798272000,"amount":"-05.50","description":"Fishing bait","payee":"John's Fishin Shack","memo":"JOHNS FISHIN SHACK BAIT","mcc":"5812"},
             {"id":"p1","posted":0,"transacted_at":1798272000,"amount":"-3.00","description":"Grocery","payee":null,"memo":null,"mcc":null}],
           "holdings":[]},
          {"id":"miles","name":"Miles","conn_id":"CON-DEMO","currency":"https://example.test/miles","balance":"12"}]}"#;

    #[test]
    fn an_answer_is_read_with_its_quirks() {
        let s = seen(serde_json::from_str(DEMO).unwrap()).unwrap();
        assert!(!s.one_needs_sign_in);
        // Miles are not money.
        assert_eq!(s.accounts.len(), 1);
        let a = &s.accounts[0];
        assert_eq!(a.remote_id, "CON-DEMO/Demo Savings");
        assert_eq!(a.bank.as_deref(), Some("SimpleFIN Bridge"));
        assert_eq!(a.balance.as_ref().unwrap().as_str(), "113845.51");
        assert_eq!(a.lines[0].amount.as_str(), "-5.5");
        assert_eq!(a.lines[0].who.as_deref(), Some("John's Fishin Shack"));
        assert!(!a.lines[0].pending);
        assert!(a.lines[1].pending);
        assert_eq!(a.lines[1].day, a.lines[0].day);
    }

    #[test]
    fn a_bank_to_sign_in_to_again_is_told_beside_the_others() {
        let s = |json: &str| seen(serde_json::from_str(json).unwrap());
        let one = r#"{"errlist":[{"code":"con.auth","msg":"x"},{"code":"gen.api","msg":"capped"}],
            "accounts":[{"id":"1","name":"A","currency":"USD"}]}"#;
        assert!(s(one).unwrap().one_needs_sign_in);
        assert_eq!(
            s(r#"{"errlist":[{"code":"con.auth"}],"accounts":[]}"#),
            Err(Failure::NeedsSignIn)
        );
        assert_eq!(
            s(r#"{"errlist":[{"code":"gen.auth"}],"accounts":[]}"#),
            Err(Failure::AuthFailed)
        );
        assert_eq!(s(r#"{"accounts":[]}"#), Err(Failure::NoAccounts));
    }

    #[test]
    fn a_token_only_leads_to_the_service() {
        let s = Settings::default();
        assert!(allowed(&s, "https://bridge.simplefin.org/simplefin/claim/abc").is_ok());
        for bad in [
            "https://example.test/simplefin/claim/abc",
            "http://bridge.simplefin.org/simplefin/claim/abc",
            "https://bridge.simplefin.org:8443/x",
            "https://bridge.simplefin.org.example.test/x",
            "https://169.254.169.254/latest",
        ] {
            assert_eq!(allowed(&s, bad).err(), Some(Failure::NotAllowed), "{bad}");
        }
        assert_eq!(percent("a%40b").as_deref(), Some("a@b"));
        assert_eq!(percent("a%4"), None);
    }
}

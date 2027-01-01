//! What currencies are worth, for the pages people arrange (ADR-0288): the reference rates of the European Central Bank,
//! published once each working day.
//!
//! - One public file is read, the same for everybody: neither the amounts nor the currencies of anyone leave this server.
//! - It is kept in memory for two hours, for everyone, and only read when a page shows it. A service that does not answer
//!   is not asked again for five minutes; meanwhile the last rates are given, with their day.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use bragnan_core::error::{Error, ErrorKind};
use serde::Serialize;
use utoipa::ToSchema;

const URL: &str = "https://www.ecb.europa.eu/stats/eurofxref/eurofxref-daily.xml";
const KEPT: Duration = Duration::from_secs(2 * 3600);
/// After a failure.
const LATER: Duration = Duration::from_secs(5 * 60);

#[derive(Debug, Clone, Serialize, PartialEq, ToSchema)]
#[schema(as = CurrencyRates)]
pub struct Rates {
    /// The day they were published, `2027-07-14`.
    pub day: String,
    /// What a euro is worth in each currency, by its code. The euro itself is there, at 1.
    pub per_euro: BTreeMap<String, f64>,
}

#[derive(Default)]
struct Kept {
    asked: Option<Instant>,
    failed: bool,
    last: Option<Rates>,
}

/// The last rates that were read.
#[derive(Default)]
pub struct Reader(Mutex<Kept>);

impl Reader {
    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub async fn now(&self) -> Result<Rates, Error> {
        let ask = {
            let mut kept = self.kept();
            let long = if kept.failed { LATER } else { KEPT };
            let ask = kept.asked.is_none_or(|at| at.elapsed() >= long);
            if ask {
                // Taken now, so that ten pages opened together ask once.
                kept.asked = Some(Instant::now());
                kept.failed = true;
            }
            ask
        };
        if ask {
            let read = crate::weather::body(URL).await.as_deref().and_then(read);
            let mut kept = self.kept();
            kept.failed = read.is_none();
            if read.is_some() {
                kept.last = read;
            }
        }
        self.kept().last.clone().ok_or_else(|| {
            Error::new(
                ErrorKind::Unavailable,
                "The European Central Bank did not answer. It is asked again in a few minutes.",
            )
        })
    }
}

/// `<Cube><Cube time='2026-12-31'><Cube currency='USD' rate='1.17'/>…`
fn read(body: &[u8]) -> Option<Rates> {
    let document = roxmltree::Document::parse(std::str::from_utf8(body).ok()?).ok()?;
    let mut day = None;
    let mut per_euro = BTreeMap::from([("EUR".to_owned(), 1.0)]);
    for cube in document.descendants().filter(|n| n.tag_name().name() == "Cube") {
        if let Some(said) = cube.attribute("time") {
            let known = time::Date::parse(said, time::macros::format_description!("[year]-[month]-[day]"));
            day = Some(known.ok()?.to_string());
        }
        let (Some(code), Some(rate)) = (cube.attribute("currency"), cube.attribute("rate")) else {
            continue;
        };
        let rate: f64 = rate.parse().ok()?;
        if code.len() == 3 && code.bytes().all(|b| b.is_ascii_uppercase()) && rate.is_finite() && rate > 0.0 {
            per_euro.insert(code.to_owned(), rate);
        }
    }
    (per_euro.len() > 1).then_some(Rates { day: day?, per_euro })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    const SAID: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<gesmes:Envelope xmlns:gesmes="http://www.gesmes.org/xml/2002-08-01" xmlns="http://www.ecb.int/vocabulary/2002-08-01/eurofxref">
  <gesmes:subject>Reference rates</gesmes:subject>
  <Cube><Cube time='2027-01-04'><Cube currency='USD' rate='1.25'/><Cube currency='JPY' rate='160.5'/></Cube></Cube>
</gesmes:Envelope>"#;

    #[test]
    fn the_file_of_the_bank_is_read() {
        let rates = read(SAID.as_bytes()).unwrap();
        assert_eq!(rates.day, "2027-01-04");
        assert_eq!(
            rates.per_euro.into_iter().collect::<Vec<_>>(),
            [("EUR".into(), 1.0), ("JPY".into(), 160.5), ("USD".into(), 1.25)]
        );
    }

    #[test]
    fn anything_else_is_not_rates() {
        assert_eq!(read(b"<html>Service unavailable</html>"), None);
        assert_eq!(read(SAID.replace("2027-01-04", "soon").as_bytes()), None);
        assert_eq!(read(SAID.replace("'1.25'", "'a lot'").as_bytes()), None);
        let none = SAID.replace("rate=", "was=");
        assert_eq!(read(none.as_bytes()), None);
        // A document that defines things of its own is refused by the reader.
        assert_eq!(
            read(format!("<!DOCTYPE x [<!ENTITY a \"b\">]>{SAID}").as_bytes()),
            None
        );
    }

    #[tokio::test]
    async fn the_last_rates_stay_while_the_bank_does_not_answer() {
        let reader = Reader::default();
        *reader.kept() = Kept {
            asked: Some(Instant::now()),
            failed: true,
            last: None,
        };
        assert_eq!(reader.now().await.unwrap_err().kind, ErrorKind::Unavailable);
        reader.kept().last = read(SAID.as_bytes());
        assert_eq!(reader.now().await.unwrap().day, "2027-01-04");
    }
}

//! What a new page begins with (`starts` of `contracts/page-tiles.json`): widgets that are set already, the data they share, a table
//! with a few rows, and an API that is read without a key. All of it belongs to the person, who changes it like the rest.
//!
//! In the contract, `@word` is a text of `messages/`, in the language of the person; `~name` is the data, the table or the API made
//! for this page, whatever it came to be called; `+3` and `-3` are days from today. The demo makes them the same way
//! (`packages/demo/src/starts.ts`).

use std::collections::BTreeMap;
use std::sync::LazyLock;

use bragnan_apis::store;
use bragnan_apis::{Auth, Custom, Setup};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::locale;
use bragnan_db::{Scope, Tx, db_err, sqlx};
use bragnan_tables::rows::{self, RowRequest, Saving};
use bragnan_tables::{Actor, TableRequest};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use time::{Date, Duration};
use uuid::Uuid;

use crate::values::{self, Request};
use crate::{Start, colour, kinds, put, words};

/// What it may use here: what the instance has (`needs` of the contract), and whether a person is making it themselves. Only they
/// connect an API, never the assistant: it would give itself another way out.
pub struct Here<'a> {
    pub has: &'a (dyn Fn(&str) -> bool + Send + Sync),
    pub may_connect: bool,
}

impl Here<'_> {
    /// The assistant makes it, for the person.
    pub fn assistant() -> Here<'static> {
        Here {
            has: &|_| true,
            may_connect: false,
        }
    }

    fn offers(&self, needs: Option<&str>) -> bool {
        match needs {
            None => true,
            Some("connect") => self.may_connect,
            Some(switch) => (self.has)(switch),
        }
    }
}

/// Of a text, by its start and its name.
type Texts = BTreeMap<String, BTreeMap<String, String>>;

static TEXTS: LazyLock<Vec<(&'static str, Texts)>> = LazyLock::new(|| {
    macro_rules! catalogs {
        ($($locale:literal)*) => {
            vec![$(($locale, read($locale, include_str!(concat!("../messages/", $locale, ".json"))))),*]
        };
    }
    catalogs!("en" "fr" "es" "it" "de" "nl" "pt" "sv" "da" "nb" "fi" "zh" "ja" "ko" "ar" "hi" "az" "hy" "ka" "tr" "ru" "uk")
});

/// The catalogs are part of the program, and a test reads every one.
#[allow(clippy::expect_used)]
fn read(locale: &str, json: &str) -> Texts {
    serde_json::from_str(json)
        .map_err(|e| format!("messages/{locale}.json: {e}"))
        .expect("the texts of the pages to begin with")
}

/// Data of a start, as the contract has it.
#[derive(Debug, Deserialize)]
struct Shared {
    id: String,
    /// One for all the pages of the person: that of an earlier page is used again.
    #[serde(default)]
    shared: bool,
}

#[derive(Debug, Deserialize)]
struct Connected {
    name: String,
    #[serde(flatten)]
    api: Custom,
}

/// Turns what the contract says into what this page holds.
struct Words<'a> {
    start: &'a str,
    locale: &'a str,
    today: Date,
    /// What each `~name` came to be.
    made: BTreeMap<String, String>,
}

impl Words<'_> {
    fn text(&self, name: &str) -> String {
        let of = |locale: &str| {
            TEXTS
                .iter()
                .find(|(l, _)| *l == locale)
                .and_then(|(_, t)| t.get(self.start)?.get(name))
        };
        let said = of(self.locale).or_else(|| of("en")).cloned().unwrap_or_default();
        // `{guests}`, as in every catalog: a text of a page writes it with two braces, and the name it has here.
        self.made.iter().fold(said, |text, (name, real)| {
            text.replace(&format!("{{{name}}}"), &format!("{{{{{real}}}}}"))
        })
    }

    fn day(&self, said: &str) -> Option<String> {
        let days: i64 = said
            .strip_prefix('+')
            .or_else(|| said.strip_prefix('-'))?
            .parse()
            .ok()?;
        let days = if said.starts_with('-') { -days } else { days };
        Some(self.today.saturating_add(Duration::days(days)).to_string())
    }

    fn said(&self, said: &str) -> String {
        if let Some(name) = said.strip_prefix('@') {
            return self.text(name);
        }
        if let Some(day) = self.day(said) {
            return day;
        }
        // The longest names first: one may begin another.
        let mut names: Vec<_> = self.made.iter().collect();
        names.sort_by_key(|(name, _)| std::cmp::Reverse(name.len()));
        names.into_iter().fold(said.to_owned(), |text, (name, real)| {
            text.replace(&format!("~{name}"), real)
        })
    }

    fn whole(&self, given: &Value) -> Value {
        match given {
            Value::String(s) => json!(self.said(s)),
            Value::Array(all) => all.iter().map(|v| self.whole(v)).collect(),
            Value::Object(all) => Value::Object(self.cells(all)),
            other => other.clone(),
        }
    }

    fn cells(&self, given: &Map<String, Value>) -> Map<String, Value> {
        given.iter().map(|(k, v)| (self.said(k), self.whole(v))).collect()
    }

    fn read<T: serde::de::DeserializeOwned>(&self, given: &Value) -> Result<T, Error> {
        serde_json::from_value(self.whole(given))
            .map_err(|e| Error::new(ErrorKind::Internal, format!("contracts/page-tiles.json: {e}")))
    }
}

/// Puts on a new page what it begins with.
pub(crate) async fn fill(tx: &mut Tx, page: Uuid, start: &Start, here: &Here<'_>) -> Result<(), Error> {
    if !here.offers(start.needs.as_deref()) {
        return Err(Error::field("start", "not_allowed"));
    }
    let (tenant_id, user_id, locale, today): (Uuid, Uuid, String, Date) = sqlx::query_as(
        "SELECT tenant_id, id, locale, (now() AT TIME ZONE timezone)::date FROM users WHERE id = app_user()",
    )
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    let mut words_of = Words {
        start: &start.id,
        locale: locale::supported(&locale),
        today,
        made: BTreeMap::new(),
    };
    if let Some(table) = &start.table {
        let id = table_of(tx, &words_of, table, Actor::user(user_id)).await?;
        words_of.made.insert("table".into(), id.to_string());
    }
    if let Some(api) = &start.api {
        let id = connected(tx, Scope { tenant_id, user_id }, words_of.read(api)?).await?;
        words_of.made.insert("api".into(), id.to_string());
    }
    for given in &start.values {
        let Shared { id, shared } = words_of.read(given)?;
        let mut req: Request = words_of.read(given)?;
        let known = if shared { known(tx, &req).await? } else { None };
        let name = match known {
            Some(name) => name,
            None => {
                req.everywhere = Some(shared);
                req.pages = Some(vec![page]);
                let made = values::create(tx, &req).await?;
                if start.api.is_some() {
                    values::approve(tx, made.id).await?;
                }
                made.name
            }
        };
        words_of.made.insert(id, name);
    }
    for tile in &start.tiles {
        if !here.offers(tile.needs.as_deref()) {
            continue;
        }
        let config = words_of.whole(tile.config.as_ref().unwrap_or(&json!({})));
        let config = match &tile.config {
            Some(_) => kinds::checked(tx, &tile.kind, &config).await?,
            None => config,
        };
        let title = tile.title.as_deref().map(|t| words_of.said(t));
        let title = words("title", title.as_deref().unwrap_or_default(), crate::MAX_TITLE)?;
        let title = (!title.is_empty()).then_some(title.as_str());
        let accent = colour(tile.colour.as_deref())?.flatten();
        let [x, y, w, h] = tile.at;
        let id = put(
            tx,
            page,
            &tile.kind,
            title,
            accent.as_deref(),
            &config,
            (x, y, w, h),
        )
        .await?;
        let used = values::used(title, &config);
        if !used.is_empty() {
            values::link(tx, page, id, &used).await?;
        }
    }
    Ok(())
}

/// Data of the person that is for all their pages and says the same.
async fn known(tx: &mut Tx, req: &Request) -> Result<Option<String>, Error> {
    let all = values::list(tx).await?;
    Ok(all
        .into_iter()
        .find(|v| {
            v.everywhere
                && v.access == "own"
                && Some(&v.label) == req.label.as_ref()
                && Some(v.kind) == req.kind
        })
        .map(|v| v.name))
}

async fn table_of(tx: &mut Tx, words: &Words<'_>, given: &Value, actor: Actor) -> Result<Uuid, Error> {
    #[derive(Deserialize)]
    struct Filled {
        rows: Vec<Map<String, Value>>,
    }
    let Filled { rows } = words.read(given)?;
    let looks: TableRequest = words.read(given)?;
    let table = bragnan_tables::create(tx, actor, looks).await?.table.id;
    let rows = rows
        .into_iter()
        .map(|cells| RowRequest {
            cells,
            ..RowRequest::default()
        })
        .collect();
    let all = Saving {
        rows,
        ..Saving::default()
    };
    rows::save(tx, actor, table, all).await?;
    Ok(table)
}

/// The connection to an API that asks for no key: the one that is there already, or a new one. It only reads.
async fn connected(tx: &mut Tx, scope: Scope, given: Connected) -> Result<Uuid, Error> {
    let Connected { name, api } = given;
    let same = |c: &store::Connection| {
        c.enabled
            && c.setup.as_ref().is_some_and(|s| match &s.0 {
                Setup::Custom(was) => was.base_url == api.base_url && was.auth == Auth::None,
                Setup::Service { .. } => false,
            })
    };
    if let Some(there) = store::list(tx).await?.iter().find(|c| same(c)) {
        return Ok(there.id);
    }
    let setup = Setup::Custom(api);
    let new = store::New {
        name: &name,
        setup: &setup,
        secret_id: None,
        allow_changes: false,
    };
    Ok(store::create(tx, scope, new).await?.id)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use std::collections::BTreeSet;

    use super::*;

    /// What is named in the contract: `@word` and `~name`.
    fn named(given: &Value, mark: char, out: &mut BTreeSet<String>) {
        let said = |text: &str| -> Vec<String> {
            text.split(mark)
                .skip(1)
                .map(|part| {
                    part.chars()
                        .take_while(|c| c.is_ascii_lowercase() || *c == '_')
                        .collect()
                })
                .filter(|name: &String| !name.is_empty())
                .collect()
        };
        match given {
            Value::String(s) => out.extend(said(s)),
            Value::Array(all) => all.iter().for_each(|v| named(v, mark, out)),
            Value::Object(all) => {
                for (key, v) in all {
                    out.extend(said(key));
                    named(v, mark, out);
                }
            }
            _ => {}
        }
    }

    fn holes(text: &str) -> BTreeSet<&str> {
        text.split('{')
            .skip(1)
            .filter_map(|p| p.split_once('}').map(|(name, _)| name))
            .collect()
    }

    #[test]
    fn every_word_of_a_start_is_in_every_language() {
        let whole: Value = serde_json::from_str(include_str!("../../../contracts/page-tiles.json")).unwrap();
        for start in whole["starts"].as_array().unwrap() {
            let id = start["id"].as_str().unwrap();
            let mut said = BTreeSet::new();
            named(start, '@', &mut said);
            let mut made = BTreeSet::new();
            named(start, '~', &mut made);
            let values = start["values"].as_array().cloned().unwrap_or_default();
            let there: BTreeSet<String> = values
                .iter()
                .map(|v| v["id"].as_str().unwrap().to_owned())
                .chain(start.get("table").map(|_| "table".to_owned()))
                .chain(start.get("api").map(|_| "api".to_owned()))
                .collect();
            assert!(made.is_subset(&there), "{id}: {made:?} of {there:?}");
            let english = TEXTS[0].1.get(id).cloned().unwrap_or_default();
            assert_eq!(said, english.keys().cloned().collect(), "{id}");
            for (locale, texts) in TEXTS.iter() {
                for (name, text) in &english {
                    let here = &texts[id][name];
                    assert!(!here.trim().is_empty(), "{locale} {id}.{name}");
                    assert_eq!(holes(here), holes(text), "{locale} {id}.{name}");
                    assert!(holes(text).iter().all(|h| there.contains(*h)), "{id}.{name}");
                }
            }
        }
    }

    #[test]
    fn what_is_made_has_the_name_it_was_given() {
        let words = Words {
            start: "event",
            locale: "en",
            today: Date::from_calendar_date(2027, time::Month::January, 30).unwrap(),
            made: [("guests", "guests_2"), ("day", "day_of_the_party")]
                .map(|(a, b)| (a.to_owned(), b.to_owned()))
                .into(),
        };
        assert!(words.text("list").contains("**{{guests_2}}**"));
        assert_eq!(words.said("ceil(~guests / 3)"), "ceil(guests_2 / 3)");
        assert_eq!(words.said("+3"), "2027-02-02");
        assert_eq!(words.said("-30"), "2026-12-31");
        assert_eq!(words.said("+"), "+");
        assert_eq!(
            words.whole(&json!({ "@more": ["~day", 1] })),
            json!({ "One more guest": ["day_of_the_party", 1] })
        );
    }
}

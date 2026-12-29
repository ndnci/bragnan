//! How to read what a service holds: which call, where its things are in the answer, how to ask for the following ones, and
//! which part goes in which column. The assistant writes it once, from an answer it read; the server follows it, without a
//! model.
//!
//! Places are JSON pointers, with `*` for each thing of a list: `/properties/Name/title/*/plain_text`.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// Columns filled by one copy, at most.
pub const MAX_COLUMNS: usize = 60;
const MAX_PLACE: usize = 400;

/// How the following page is asked for.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Next {
    /// Where the answer says it: a cursor to send back, or, without `into`, the address of the following page.
    #[serde(default)]
    pub from: Option<String>,
    /// Where it goes in the call: `/query/offset`, `/body/start_cursor`, `/variables/after`.
    #[serde(default)]
    pub into: Option<String>,
    /// Without `from`: pages or things are counted, from this number…
    #[serde(default)]
    pub first: Option<i64>,
    /// …and this many more each time.
    #[serde(default)]
    pub step: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Column {
    /// The key or the name of a column of the table.
    pub into: String,
    pub from: String,
    /// Between the parts, when there are several and the column holds one text.
    #[serde(default)]
    pub join: Option<String>,
}

/// What each thing holds that takes a call of its own, such as the text of a page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Inside {
    /// With `{id}` where the name of the thing goes.
    pub path: String,
    #[serde(default)]
    pub query: Option<Map<String, Value>>,
    pub items: String,
    /// Where the text of each is; the first place that holds something.
    pub from: Vec<String>,
    pub into: String,
    #[serde(default)]
    pub next: Option<Next>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    /// As `api_read` takes it: `method`, `path`, `query`, `body`, `headers`, or `graphql` and `variables`.
    pub call: Map<String, Value>,
    /// Where the list is in the answer; empty when the answer is the list.
    #[serde(default)]
    pub items: String,
    /// Where the name of a thing is, in it: what tells it from the others for good.
    pub id: String,
    #[serde(default)]
    pub next: Option<Next>,
    /// Where the answer says how many there are in all.
    #[serde(default)]
    pub total: Option<String>,
    pub columns: Vec<Column>,
    #[serde(default)]
    pub inside: Option<Inside>,
}

/// The page to read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    /// Sent back in the call.
    Cursor(Value),
    /// Read there instead.
    Address(String),
}

/// What a page says of the following one.
#[derive(Debug, PartialEq, Eq)]
pub enum After {
    End,
    Page(Place),
}

fn pointer(place: &str) -> bool {
    place.chars().count() <= MAX_PLACE && (place.is_empty() || place.starts_with('/'))
}

impl Next {
    fn check(&self, at: &str) -> Result<(), String> {
        let said = self.from.as_deref().is_none_or(|p| pointer(p) && !p.is_empty());
        let goes = self.into.as_deref().is_none_or(|p| {
            ["/query/", "/body/", "/variables/"]
                .iter()
                .any(|s| p.len() > s.len() && p.starts_with(s))
                && pointer(p)
        });
        if !said || !goes {
            return Err(format!(
                "{at}: `from` is a place in the answer, `into` one under /query, /body or /variables."
            ));
        }
        match (&self.from, &self.into, self.step) {
            (Some(_), _, None) => Ok(()),
            (None, Some(_), Some(step)) if step > 0 => Ok(()),
            _ => Err(format!(
                "{at}: give `from` (a cursor with `into`, or the address of the following page), or `into` with `first` and \
                 `step`."
            )),
        }
    }

    /// The first place of a list that is counted; nothing to say otherwise.
    pub fn start(&self) -> Option<Place> {
        (self.from.is_none()).then(|| Place::Cursor(json!(self.first.unwrap_or(0))))
    }

    /// What follows a page of `count` things that was read at `place`.
    pub fn after(&self, place: Option<&Place>, answer: &Value, count: usize) -> After {
        let Some(from) = &self.from else {
            let now = match place {
                Some(Place::Cursor(v)) => v.as_i64(),
                _ => self.first,
            }
            .unwrap_or(0);
            return if count == 0 {
                After::End
            } else {
                After::Page(Place::Cursor(json!(now + self.step.unwrap_or(1))))
            };
        };
        match answer.pointer(from) {
            None | Some(Value::Null | Value::Bool(false)) => After::End,
            Some(Value::String(s)) if s.is_empty() => After::End,
            Some(v) if self.into.is_some() => After::Page(Place::Cursor(v.clone())),
            Some(Value::String(s)) => After::Page(Place::Address(s.clone())),
            Some(_) => After::End,
        }
    }
}

impl Recipe {
    /// In words for the assistant.
    pub fn check(&self) -> Result<(), String> {
        if !pointer(&self.items) || !pointer(&self.id) || self.id.is_empty() || self.id.contains("/*") {
            return Err(
                "items and id are JSON pointers (`/results`, `/id`), and id names one value of each thing."
                    .into(),
            );
        }
        if self.total.as_deref().is_some_and(|p| !pointer(p)) {
            return Err("total is a JSON pointer in the answer.".into());
        }
        if self.columns.is_empty() || self.columns.len() > MAX_COLUMNS {
            return Err(format!("Give 1 to {MAX_COLUMNS} columns."));
        }
        for (i, c) in self.columns.iter().enumerate() {
            if !pointer(&c.from) || c.from.is_empty() {
                return Err(format!(
                    "columns.{i}.from is a JSON pointer in one thing, with * for each part of a list."
                ));
            }
            if self.columns[..i].iter().any(|o| o.into == c.into) {
                return Err(format!("columns.{i}.into: “{}” is filled twice.", c.into));
            }
        }
        if let Some(following) = &self.next {
            following.check("next")?;
        }
        if let Some(inside) = &self.inside {
            if !inside.path.contains("{id}") {
                return Err("inside.path holds {id}, where the name of each thing goes.".into());
            }
            if !pointer(&inside.items)
                || inside.from.is_empty()
                || inside.from.len() > 40
                || !inside.from.iter().all(|p| pointer(p) && !p.is_empty())
            {
                return Err("inside.items and inside.from are JSON pointers.".into());
            }
            if self.columns.iter().any(|c| c.into == inside.into) {
                return Err(format!("inside.into: “{}” is filled twice.", inside.into));
            }
            if let Some(following) = &inside.next {
                following.check("inside.next")?;
            }
        }
        Ok(())
    }

    /// The call that reads the page at `place`.
    pub fn call_at(&self, place: Option<&Place>, base_url: &str) -> Result<Value, &'static str> {
        call_at(&self.call, self.next.as_ref(), place, base_url)
    }
}

/// `call` for the page at `place`. The address of a following page is read on the service itself only.
pub fn call_at(
    call: &Map<String, Value>,
    following: Option<&Next>,
    place: Option<&Place>,
    base_url: &str,
) -> Result<Value, &'static str> {
    let mut call = Value::Object(call.clone());
    match place {
        None => {}
        Some(Place::Cursor(v)) => {
            let into = following.and_then(|n| n.into.as_deref()).unwrap_or_default();
            put(&mut call, into, v.clone());
        }
        Some(Place::Address(said)) => {
            let (path, query) = on_the_service(said, base_url).ok_or("another_address")?;
            call["path"] = json!(path);
            call["query"] = query;
        }
    }
    Ok(call)
}

/// The path and the query of `said` on the service, which may give a whole address or the end of one.
fn on_the_service(said: &str, base_url: &str) -> Option<(String, Value)> {
    let base = bragnan_net::Url::parse(&format!("{}/", base_url.trim_end_matches('/'))).ok()?;
    let url = base.join(said).ok()?;
    if url.origin() != base.origin() {
        return None;
    }
    let path = url.path().strip_prefix(base.path().trim_end_matches('/'))?;
    if !path.starts_with('/') {
        return None;
    }
    let mut query = Map::new();
    for (k, v) in url.query_pairs() {
        match query.get_mut(&*k) {
            Some(Value::Array(all)) => all.push(json!(v)),
            Some(one) => *one = json!([one.clone(), v]),
            None => {
                query.insert(k.into_owned(), json!(v));
            }
        }
    }
    Some((path.to_owned(), Value::Object(query)))
}

fn key_of(part: &str) -> String {
    part.replace("~1", "/").replace("~0", "~")
}

/// Writes `value` at a pointer, making the objects on the way.
fn put(root: &mut Value, at: &str, value: Value) {
    let mut now = root;
    for part in at.split('/').skip(1) {
        if !now.is_object() {
            *now = json!({});
        }
        now = &mut now[key_of(part).as_str()];
    }
    *now = value;
}

/// Everything at a place, `*` standing for each thing of a list.
pub fn at<'a>(root: &'a Value, place: &str) -> Vec<&'a Value> {
    let mut found = vec![root];
    for part in place.split('/').skip(1) {
        let key = key_of(part);
        found = found
            .into_iter()
            .flat_map(|v| -> Vec<&Value> {
                match v {
                    Value::Array(all) if key == "*" => all.iter().collect(),
                    Value::Object(all) if key == "*" => all.values().collect(),
                    Value::Array(all) => key
                        .parse::<usize>()
                        .ok()
                        .and_then(|i| all.get(i))
                        .into_iter()
                        .collect(),
                    Value::Object(all) => all.get(&key).into_iter().collect(),
                    _ => Vec::new(),
                }
            })
            .collect();
    }
    found.retain(|v| !v.is_null());
    found
}

/// One value as a text; nothing for what is not one value.
pub fn text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.replace('\0', "")),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
    .filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]
    use super::*;

    fn following(from: Option<&str>, into: Option<&str>, step: Option<i64>) -> Next {
        Next {
            from: from.map(Into::into),
            into: into.map(Into::into),
            first: step.map(|_| 1),
            step,
        }
    }

    fn recipe(next: Option<Next>) -> Recipe {
        Recipe {
            call: json!({ "method": "POST", "path": "/v1/things/query", "body": { "page_size": 100 } })
                .as_object()
                .unwrap()
                .clone(),
            items: "/results".into(),
            id: "/id".into(),
            next,
            total: None,
            columns: vec![Column {
                into: "name".into(),
                from: "/properties/Name/title/*/plain_text".into(),
                join: None,
            }],
            inside: None,
        }
    }

    #[test]
    fn a_cursor_goes_back_where_the_service_wants_it() {
        let n = following(Some("/next_cursor"), Some("/body/start_cursor"), None);
        let r = recipe(Some(n.clone()));
        r.check().unwrap();
        assert_eq!(n.start(), None);
        let After::Page(place) = n.after(None, &json!({ "next_cursor": "abc" }), 100) else {
            panic!("there is another page")
        };
        let call = r.call_at(Some(&place), "https://api.example.com").unwrap();
        assert_eq!(call["body"], json!({ "page_size": 100, "start_cursor": "abc" }));
        for end in [
            json!({ "next_cursor": null }),
            json!({}),
            json!({ "next_cursor": "" }),
        ] {
            assert_eq!(n.after(None, &end, 100), After::End);
        }
    }

    #[test]
    fn pages_are_counted_until_one_is_empty() {
        let n = following(None, Some("/query/page"), Some(1));
        let r = recipe(Some(n.clone()));
        r.check().unwrap();
        let first = n.start();
        assert_eq!(
            r.call_at(first.as_ref(), "https://a.example").unwrap()["query"]["page"],
            1
        );
        assert_eq!(
            n.after(first.as_ref(), &json!([]), 3),
            After::Page(Place::Cursor(json!(2)))
        );
        assert_eq!(n.after(first.as_ref(), &json!([]), 0), After::End);
    }

    #[test]
    fn the_address_of_a_following_page_stays_on_the_service() {
        let r = recipe(Some(following(Some("/links/following"), None, None)));
        r.check().unwrap();
        let base = "https://api.example.com/api/v2";
        let read = |s: &str| r.call_at(Some(&Place::Address(s.into())), base);
        let call = read("https://api.example.com/api/v2/rows?offset=100&tag=a&tag=b").unwrap();
        assert_eq!(call["path"], "/rows");
        assert_eq!(call["query"], json!({ "offset": "100", "tag": ["a", "b"] }));
        for elsewhere in [
            "https://evil.example/api/v2/rows",
            "http://api.example.com/api/v2/rows",
            "https://api.example.com/other",
            "https://api.example.com/api/v2evil/rows",
        ] {
            assert_eq!(read(elsewhere), Err("another_address"), "{elsewhere}");
        }
    }

    #[test]
    fn a_place_can_go_through_lists_and_any_name() {
        let thing = json!({
            "a/b": { "Due. date": 3 },
            "tags": [{ "name": "x" }, { "name": null }, { "name": "y" }],
        });
        let texts = |p: &str| at(&thing, p).into_iter().filter_map(text).collect::<Vec<_>>();
        assert_eq!(texts("/a~1b/Due. date"), ["3"]);
        assert_eq!(texts("/tags/*/name"), ["x", "y"]);
        assert_eq!(texts("/tags/0/name"), ["x"]);
        assert!(texts("/nothing/*/here").is_empty());
    }

    #[test]
    fn a_recipe_that_cannot_be_followed_is_said() {
        for wrong in [
            following(None, None, None),
            following(Some("/n"), Some("/path"), None),
            following(None, Some("/query/page"), Some(0)),
            following(Some("cursor"), None, None),
        ] {
            assert!(recipe(Some(wrong)).check().is_err());
        }
        let mut twice = recipe(None);
        twice.columns.push(twice.columns[0].clone());
        assert!(twice.check().is_err());
    }
}

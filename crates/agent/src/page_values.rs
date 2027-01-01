//! Data of pages that is read in an API its owner connected (ADR-0289).
//!
//! - Only a screen of the owner has it read, with their key, and only once it is time: nothing runs when nobody looks.
//! - It only reads, by GET, through the same way in as the assistant (`tools::apis`): the same guard, the same rules.
//! - An API that fails is asked later and later, then no more until the owner asks: `bragnan_pages::values` counts.

use bragnan_apis::store;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::db_err;
use bragnan_pages::values;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::live::Live;
use crate::policy::{self, Decision};
use crate::tools::apis;

/// What is shown of an answer to choose a value in it: enough of a list to see what it is made of.
const FIRST: usize = 20;
const LONGEST: usize = 200;
const DEEPEST: usize = 12;
/// Parts of an answer that are shown.
const MOST_PARTS: usize = 2_000;

impl Live<'_> {
    /// Reads one again when it is time, or when its owner asks, and gives it as it is then.
    pub async fn read_value(&self, id: Uuid, pressed: bool) -> Result<values::Value, Error> {
        let mut tx = self.db.scoped(self.scope).await?;
        let Some(what) = values::to_read(&mut tx, id, pressed).await? else {
            let now = values::get(&mut tx, id).await?;
            tx.commit().await.map_err(db_err)?;
            return Ok(now);
        };
        if pressed && !what.approved {
            values::approve(&mut tx, id).await?;
        }
        let refused = match policy::decide(&mut tx, self.scope, &apis::READ_DEF).await? {
            Decision::Allow => None,
            Decision::Ask if what.approved || pressed => None,
            // The assistant wrote it, and they want to be asked: it waits for them to press.
            Decision::Ask => {
                values::wait(&mut tx, id).await?;
                let now = values::get(&mut tx, id).await?;
                tx.commit().await.map_err(db_err)?;
                return Ok(now);
            }
            Decision::Deny(_) => Some("not_allowed"),
        };
        let mine = values::ask(&mut tx, &what).await?;
        let connection = match store::get(&mut tx, what.connection_id).await {
            Ok(c) => Some(c),
            Err(e) if e.kind == ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        tx.commit().await.map_err(db_err)?;
        if mine {
            let answer = match (refused, &connection) {
                (Some(code), _) => Err(code.to_owned()),
                (None, None) => Err("no_connection".to_owned()),
                (None, Some(c)) => {
                    let (told, asks) = told(&what.path);
                    self.asked(c, &told, &asks).await?.map_err(|(code, _)| code)
                }
            };
            let mut tx = self.db.scoped(self.scope).await?;
            values::answered(&mut tx, &what, answer.as_ref().map_err(String::as_str)).await?;
            tx.commit().await.map_err(db_err)?;
        }
        let mut tx = self.db.scoped(self.scope).await?;
        let now = values::get(&mut tx, id).await?;
        tx.commit().await.map_err(db_err)?;
        Ok(now)
    }

    /// What an API answers at an address, for the person to choose a value in it: what they press is their agreement.
    pub async fn try_value(&self, connection: Uuid, path: &str) -> Result<Result<Value, String>, Error> {
        let mut tx = self.db.scoped(self.scope).await?;
        let denied = matches!(
            policy::decide(&mut tx, self.scope, &apis::READ_DEF).await?,
            Decision::Deny(_)
        );
        let connection = store::get(&mut tx, connection).await?;
        tx.commit().await.map_err(db_err)?;
        if denied {
            return Ok(Err("not_allowed".into()));
        }
        let (told, asks) = told(path);
        let answer = self.asked(&connection, &told, &asks).await?;
        Ok(answer.map_err(|(code, _)| code).map(|v| {
            let mut left = MOST_PARTS;
            short(&v, 0, &mut left)
        }))
    }
}

/// The question, and the same in a few words: without what it carries after `?`.
fn told(path: &str) -> (Value, String) {
    let shown = path.split('?').next().unwrap_or(path);
    (
        json!({ "method": "GET", "path": path }),
        format!("GET {}", shown.chars().take(160).collect::<String>()),
    )
}

/// An answer with its lists and its texts cut: every place that is left is where it was, so a pointer still finds it.
fn short(value: &Value, depth: usize, left: &mut usize) -> Value {
    if *left == 0 || depth > DEEPEST {
        return Value::Null;
    }
    *left -= 1;
    match value {
        Value::Array(all) => all
            .iter()
            .take(FIRST)
            .map(|v| short(v, depth + 1, left))
            .collect(),
        Value::Object(all) => {
            let mut out = Map::new();
            for (key, v) in all {
                if *left == 0 {
                    break;
                }
                out.insert(key.clone(), short(v, depth + 1, left));
            }
            Value::Object(out)
        }
        Value::String(s) if s.chars().count() > LONGEST => {
            let cut: String = s.chars().take(LONGEST).collect();
            json!(format!("{cut}…"))
        }
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is left of an answer: a place without its value is no part.
    fn parts(value: &Value) -> usize {
        match value {
            Value::Null => 0,
            Value::Array(all) => 1 + all.iter().map(parts).sum::<usize>(),
            Value::Object(all) => 1 + all.values().map(parts).sum::<usize>(),
            _ => 1,
        }
    }

    #[test]
    fn a_long_answer_is_cut_and_its_places_stay() {
        let answer = json!({ "stations": (0..500).map(|n| json!({ "level": n })).collect::<Vec<_>>(), "about": "x".repeat(900) });
        let mut left = MOST_PARTS;
        let cut = short(&answer, 0, &mut left);
        assert_eq!(
            cut.pointer("/stations/19/level"),
            answer.pointer("/stations/19/level")
        );
        assert_eq!(cut["stations"].as_array().map(Vec::len), Some(FIRST));
        assert_eq!(
            cut["about"].as_str().map(|s| s.chars().count()),
            Some(LONGEST + 1)
        );
        let mut left = 5;
        let few = short(&answer, 0, &mut left);
        assert_eq!((left, parts(&few)), (0, 5));
    }

    #[test]
    fn what_a_question_carries_is_not_said() {
        let (told, asks) = told("/v1/tides?harbour=12");
        assert_eq!(told["path"], "/v1/tides?harbour=12");
        assert_eq!(asks, "GET /v1/tides");
    }
}

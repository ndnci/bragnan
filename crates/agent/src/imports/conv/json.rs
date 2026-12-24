//! Exports are often one JSON file of hundreds of megabytes: a list is read one element at a time, wherever it
//! is in the file, and the shape of a file is told without keeping any of it.

use std::fmt;
use std::io::BufReader;
use std::path::Path;

use serde::de::{DeserializeSeed, Deserializer, Error as _, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::Value;

fn reader(path: &Path) -> Result<serde_json::Deserializer<impl serde_json::de::Read<'static>>, String> {
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    Ok(serde_json::Deserializer::from_reader(BufReader::new(f)))
}

/// Reads a list one element at a time.
struct Each<'a, F>(&'a mut F);

impl<'de, F: FnMut(usize, Value) -> bool> DeserializeSeed<'de> for Each<'_, F> {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de, F: FnMut(usize, Value) -> bool> Visitor<'de> for Each<'_, F> {
    type Value = ();
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a list")
    }
    fn visit_unit<E>(self) -> Result<(), E> {
        Ok(())
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        let mut n = 0;
        let mut on = true;
        while on && let Some(v) = seq.next_element::<Value>()? {
            on = (self.0)(n, v);
            n += 1;
        }
        // The rest is walked over, so that a damaged file is told.
        while seq.next_element::<IgnoredAny>()?.is_some() {}
        Ok(())
    }
}

/// The lists of an object under some of its keys, one element at a time.
struct Under<'a, F> {
    keys: &'a [&'a str],
    each: &'a mut F,
}

impl<'de, F: FnMut(usize, Value) -> bool> Visitor<'de> for Under<'_, F> {
    type Value = ();
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an object or a list")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<(), A::Error> {
        Each(self.each).visit_seq(seq)
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        while let Some(k) = map.next_key::<String>()? {
            if self.keys.contains(&k.as_str()) {
                map.next_value_seed(Each(&mut *self.each))?;
            } else {
                map.next_value::<IgnoredAny>()?;
            }
        }
        Ok(())
    }
}

/// Each element of the list a file is, or of those it holds under `keys`. `each` returns `false` to stop.
pub fn elements(
    path: &Path,
    keys: &[&str],
    mut each: impl FnMut(usize, Value) -> bool,
) -> Result<(), String> {
    reader(path)?
        .deserialize_any(Under {
            keys,
            each: &mut each,
        })
        .map_err(|e| e.to_string())
}

/// The largest file held whole in memory, where its order asks for it.
const MAX_WHOLE: u64 = 300 * 1024 * 1024;

/// The whole of a file.
pub fn whole(path: &Path) -> Result<Value, String> {
    use serde::Deserialize;
    if std::fs::metadata(path).map_err(|e| e.to_string())?.len() > MAX_WHOLE {
        return Err("too large to be held whole".into());
    }
    Value::deserialize(&mut reader(path)?).map_err(|e| e.to_string())
}

/// What a file is, without keeping any of it.
#[derive(Debug, Default, PartialEq)]
pub struct Shape {
    /// The first element of the list it is.
    pub first: Option<Value>,
    /// The keys of the object it is.
    pub keys: Vec<String>,
}

const ENOUGH: &str = "seen enough";

struct Look<'a>(&'a mut Shape);

impl<'de> Visitor<'de> for Look<'_> {
    type Value = ();
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an object or a list")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        self.0.first = seq.next_element::<Value>()?;
        Err(A::Error::custom(ENOUGH))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        while let Some(k) = map.next_key::<String>()? {
            if self.0.keys.len() < 200 {
                self.0.keys.push(k);
            }
            map.next_value::<IgnoredAny>()?;
        }
        Ok(())
    }
}

pub fn shape(path: &Path) -> Shape {
    let mut out = Shape::default();
    if let Ok(mut d) = reader(path) {
        // A file cut short still tells what it began with.
        let _ = d.deserialize_any(Look(&mut out));
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::super::testing::file;
    use super::*;

    #[test]
    fn a_list_is_read_wherever_it_is() {
        let read = |text: &str, keys: &[&str]| {
            let mut seen = Vec::new();
            elements(&file("x.json", text), keys, |_, v| {
                seen.push(v.as_i64().unwrap());
                seen.len() < 3
            })
            .map(|()| seen)
        };
        assert_eq!(read("[1,2]", &[]).unwrap(), [1, 2]);
        assert_eq!(
            read(r#"{"a":{"b":[9]},"list":[1,2,3,4],"z":null}"#, &["list"]).unwrap(),
            [1, 2, 3]
        );
        assert_eq!(read(r#"{"list":null}"#, &["list"]).unwrap(), Vec::<i64>::new());
        assert!(read("[1,2", &[]).is_err(), "a file cut short is told");
    }

    #[test]
    fn the_shape_of_a_file_is_told() {
        let s = shape(&file("x.json", r#"[{"a":1},{"b":2}]"#));
        assert_eq!(s.first, Some(serde_json::json!({"a": 1})));
        let s = shape(&file("x.json", r#"{"data":[1],"mode":"x"}"#));
        assert_eq!(s.keys, ["data", "mode"]);
        assert_eq!(shape(&file("x.json", "hello")), Shape::default());
    }
}

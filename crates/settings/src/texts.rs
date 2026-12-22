//! The words of a setting, in each language, as its screen writes them (`build.rs`).

use std::collections::HashMap;
use std::sync::LazyLock;

use crate::catalog::{Field, Kind, Unit};

type Texts = HashMap<String, HashMap<String, HashMap<String, String>>>;

static TEXTS: LazyLock<Texts> = LazyLock::new(|| {
    serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/texts.json"))).unwrap_or_default()
});

/// A text of a setting (`name`, a field, `value_on`…); the English one for a language without it.
pub fn text(locale: &str, unit: &str, key: &str) -> Option<&'static str> {
    [locale, "en"]
        .iter()
        .find_map(|l| TEXTS.get(*l)?.get(unit)?.get(key))
        .map(String::as_str)
}

/// The name of a setting.
pub fn name(locale: &str, unit: &'static Unit) -> &'static str {
    text(locale, unit.id, "name").unwrap_or(unit.id)
}

/// What it is for, in English, for the model.
pub fn about(unit: &'static Unit) -> &'static str {
    text("en", unit.id, "about").unwrap_or_default()
}

/// The name of one of its fields; none when the setting is that field.
pub fn field(locale: &str, unit: &'static Unit, field: &Field) -> Option<&'static str> {
    (unit.fields.len() > 1).then(|| text(locale, unit.id, field.name).unwrap_or(field.name))
}

/// A value as its screen says it.
pub fn value(locale: &str, unit: &'static Unit, field: &Field, value: &str) -> String {
    match field.kind {
        Kind::Choice(_) => text(locale, unit.id, &format!("{}_{value}", field.name))
            .map_or_else(|| value.to_owned(), str::to_owned),
        _ => value.to_owned(),
    }
}

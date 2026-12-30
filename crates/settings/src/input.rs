//! What an administrator typed, made into values to check and save.

use std::collections::HashMap;

use bragnan_core::{error::Error, layouts};
use zeroize::Zeroizing;

use crate::Environment;
use crate::catalog::{Field, Kind, Unit};
use crate::store::{Stored, Values};

/// Longer than any key or list a service gives.
const MAX: usize = 16_384;
/// The same for a text of many lines: a federation of providers describes all of them in one file.
const MAX_LONG: usize = 262_144;

/// Reads what was typed for a unit. A secret left out keeps the saved one, as long as it is for the
/// same service ([`Unit::anchor`]); every other field left out or empty goes back to its default.
/// Errors name the field and say `required`, `invalid` or `too_long`.
pub fn read(
    env: &Environment,
    unit: &'static Unit,
    typed: &HashMap<String, Option<String>>,
    stored: &Stored,
) -> Result<Values, Error> {
    if let Some(unknown) = typed.keys().find(|k| unit.field(k).is_none()) {
        return Err(Error::field(unknown, "unknown"));
    }
    let mut values = Values::new();
    for f in unit.fields {
        let given = typed.get(f.name).cloned().flatten().unwrap_or_default();
        if let Some(v) = normal(f, &given)? {
            values.insert(f.name, Zeroizing::new(v));
        }
    }
    let same_service = unit
        .anchor
        .is_none_or(|a| values.get(a).map(|v| v.as_str()) == stored.value(unit.id, a));
    for f in unit.fields.iter().filter(|f| f.kind == Kind::Secret) {
        // Sent empty: removed. Not sent: kept.
        let removed = typed.get(f.name).is_some_and(|v| v.is_some());
        if same_service
            && !removed
            && !values.contains_key(f.name)
            && let Some(kept) = stored.value(unit.id, f.name)
        {
            values.insert(f.name, Zeroizing::new(kept.to_owned()));
        }
    }
    // What is about another choice is dropped, a secret first of all.
    let about = |f: &Field, values: &Values| {
        f.when
            .is_none_or(|w| values.get(w.field).is_some_and(|v| w.is.contains(&v.as_str())))
    };
    for f in unit.fields {
        if !about(f, &values) {
            values.remove(f.name);
        }
    }
    if let Some(f) = unit
        .fields
        .iter()
        .find(|f| f.required && about(f, &values) && !values.contains_key(f.name))
    {
        return Err(Error::field(f.name, "required"));
    }
    // Only defaults: nothing to keep.
    if values
        .iter()
        .all(|(name, v)| unit.field(name).and_then(|f| env.default_of(f)) == Some(v.as_str()))
    {
        values.clear();
    }
    Ok(values)
}

/// Checks values that are only proposed (ADR-0140), whatever else the setting needs: each field alone, since
/// a key may be missing, which the person types. Never a key: the error is then `secret`.
pub fn proposed(
    unit: &'static Unit,
    typed: &HashMap<String, Option<String>>,
) -> Result<std::collections::BTreeMap<String, String>, Error> {
    let mut values = std::collections::BTreeMap::new();
    for (name, given) in typed {
        let f = unit.field(name).ok_or_else(|| Error::field(name, "unknown"))?;
        if f.kind == Kind::Secret {
            return Err(Error::field(name, "secret"));
        }
        if let Some(v) = normal(f, given.as_deref().unwrap_or_default())? {
            values.insert(name.clone(), v);
        }
    }
    Ok(values)
}

/// A value as the configuration reads it, or `None` when it is empty.
fn normal(f: &Field, typed: &str) -> Result<Option<String>, Error> {
    let invalid = || Error::field(f.name, "invalid");
    let text = typed.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let most = if f.kind == Kind::Long { MAX_LONG } else { MAX };
    if text.chars().count() > most {
        return Err(Error::field(f.name, "too_long"));
    }
    let value = match f.kind {
        Kind::List => {
            let mut seen = Vec::new();
            for entry in text.split([',', '\n']).map(str::trim).filter(|e| !e.is_empty()) {
                if entry.chars().any(|c| c.is_control() || c.is_whitespace()) {
                    return Err(invalid());
                }
                if !seen.contains(&entry) {
                    seen.push(entry);
                }
            }
            seen.join(",")
        }
        Kind::Long => {
            let text = text.replace("\r\n", "\n");
            if text.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\t')) {
                return Err(invalid());
            }
            text
        }
        _ if text.chars().any(char::is_control) => return Err(invalid()),
        Kind::Text | Kind::Secret => text.to_owned(),
        Kind::Toggle => match text {
            "true" | "false" => text.to_owned(),
            _ => return Err(invalid()),
        },
        Kind::Choice(of) if of.contains(&text) => text.to_owned(),
        Kind::Choice(_) => return Err(invalid()),
        Kind::Layout => layouts::of_instance(text).ok_or_else(invalid)?,
        Kind::Number { min, max, zero } => {
            let n: u64 = text.parse().map_err(|_| invalid())?;
            if !((min..=max).contains(&n) || (zero && n == 0)) {
                return Err(Error::field(f.name, "out_of_range"));
            }
            n.to_string()
        }
        Kind::Decimal { min, max } => {
            // Written with a comma in many languages.
            let n: f64 = text.replace(',', ".").parse().map_err(|_| invalid())?;
            if !(min as f64 / 10.0..=max as f64 / 10.0).contains(&n) {
                return Err(Error::field(f.name, "out_of_range"));
            }
            n.to_string()
        }
    };
    Ok((!value.is_empty()).then_some(value))
}

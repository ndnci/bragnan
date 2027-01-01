//! What a column holds, and how a value is read before it is written: nothing reaches the database unchecked.

use std::collections::BTreeMap;

use bragnan_core::redact::looks_like_secret;
use bragnan_core::reference;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::Field;

/// Characters of a text, and of a long one.
pub const MAX_TEXT: usize = 2_000;
pub const MAX_LONG_TEXT: usize = 20_000;
/// Choices of a column.
pub const MAX_CHOICES: usize = 200;
/// Values in one cell that holds several (tags, people, files, rows, tasks).
pub const MAX_MANY: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = TableFieldKind)]
pub enum Kind {
    Text,
    LongText,
    Number,
    /// An amount in the currency of the column.
    Money,
    Checkbox,
    /// `YYYY-MM-DD`.
    Date,
    /// An instant, RFC 3339.
    DateTime,
    /// One of the choices of the column.
    Choice,
    /// Several of them.
    Tags,
    Url,
    Email,
    Phone,
    /// People of the workspace.
    Person,
    File,
    /// Rows of another table, or of this one.
    Row,
    Task,
    /// Computed from the other columns of the row.
    Formula,
}

pub const KINDS: [Kind; 17] = [
    Kind::Text,
    Kind::LongText,
    Kind::Number,
    Kind::Money,
    Kind::Checkbox,
    Kind::Date,
    Kind::DateTime,
    Kind::Choice,
    Kind::Tags,
    Kind::Url,
    Kind::Email,
    Kind::Phone,
    Kind::Person,
    Kind::File,
    Kind::Row,
    Kind::Task,
    Kind::Formula,
];

/// How a value is compared and stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Text,
    Number,
    Bool,
    Day,
    Instant,
    /// The id of a choice.
    One,
    /// A list of ids.
    Many,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Text => "text",
            Kind::LongText => "long_text",
            Kind::Number => "number",
            Kind::Money => "money",
            Kind::Checkbox => "checkbox",
            Kind::Date => "date",
            Kind::DateTime => "date_time",
            Kind::Choice => "choice",
            Kind::Tags => "tags",
            Kind::Url => "url",
            Kind::Email => "email",
            Kind::Phone => "phone",
            Kind::Person => "person",
            Kind::File => "file",
            Kind::Row => "row",
            Kind::Task => "task",
            Kind::Formula => "formula",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        KINDS.into_iter().find(|k| k.as_str() == s)
    }

    pub fn shape(self) -> Shape {
        match self {
            Kind::Text | Kind::LongText | Kind::Url | Kind::Email | Kind::Phone => Shape::Text,
            Kind::Number | Kind::Money | Kind::Formula => Shape::Number,
            Kind::Checkbox => Shape::Bool,
            Kind::Date => Shape::Day,
            Kind::DateTime => Shape::Instant,
            Kind::Choice => Shape::One,
            Kind::Tags | Kind::Person | Kind::File | Kind::Row | Kind::Task => Shape::Many,
        }
    }

    /// It names something that lives elsewhere, by its id.
    pub fn names_another(self) -> bool {
        matches!(self, Kind::Person | Kind::File | Kind::Row | Kind::Task)
    }

    /// Two rows can be told apart by it.
    pub fn can_be_unique(self) -> bool {
        matches!(
            self,
            Kind::Text | Kind::Url | Kind::Email | Kind::Phone | Kind::Number | Kind::Date
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = TableChoice)]
pub struct Choice {
    /// Given by the server when it is empty; what the rows hold.
    #[serde(default)]
    pub id: String,
    pub name: String,
    /// One of the interface's named colours.
    #[serde(default = "grey")]
    pub color: String,
}

fn grey() -> String {
    "grey".into()
}

/// What a column needs besides its kind; each kind uses its own.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = TableFieldOptions)]
pub struct Options {
    /// Of a choice and of tags.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<Choice>,
    /// Of an amount: ISO 4217.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    /// Digits shown after the point, for a number, an amount and a formula.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decimals: Option<u8>,
    /// Written after a number or a formula: `km`, `%`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    /// Of `row`: the table its rows are in. Empty once that table is deleted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table_id: Option<Uuid>,
    /// Of `formula`: arithmetic on the keys of the other columns (`price * quantity`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formula: Option<String>,
}

impl Options {
    /// What `kind` uses of them, checked. The code of what is wrong otherwise.
    pub fn checked(self, kind: Kind, keys: &[String]) -> Result<Self, (&'static str, &'static str)> {
        let mut out = Self::default();
        if matches!(kind, Kind::Choice | Kind::Tags) {
            out.choices = choices(self.choices)?;
        }
        if kind == Kind::Money {
            let code = self.currency.as_deref().unwrap_or("EUR");
            out.currency = Some(reference::currency(code).ok_or(("currency", "invalid"))?);
        }
        if matches!(kind, Kind::Number | Kind::Money | Kind::Formula) {
            if self.decimals.is_some_and(|d| d > 6) {
                return Err(("decimals", "invalid"));
            }
            out.decimals = self.decimals;
        }
        if matches!(kind, Kind::Number | Kind::Formula) {
            out.unit = self.unit.map(|u| u.trim().to_owned()).filter(|u| !u.is_empty());
            if out.unit.as_ref().is_some_and(|u| u.chars().count() > 20) {
                return Err(("unit", "too_long"));
            }
        }
        if kind == Kind::Row {
            out.table_id = Some(self.table_id.ok_or(("table_id", "required"))?);
        }
        if kind == Kind::Formula {
            let f = self.formula.unwrap_or_default().trim().to_owned();
            if f.is_empty() {
                return Err(("formula", "required"));
            }
            if !can_be_computed(&f, keys) {
                return Err(("formula", "invalid"));
            }
            out.formula = Some(f);
        }
        Ok(out)
    }

    pub fn choice(&self, id: &str) -> Option<&Choice> {
        self.choices.iter().find(|c| c.id == id)
    }

    /// By its id, or by its name as people write it.
    fn chosen(&self, said: &str) -> Option<&Choice> {
        let said = said.trim();
        self.choice(said).or_else(|| {
            let low = said.to_lowercase();
            self.choices.iter().find(|c| c.name.to_lowercase() == low)
        })
    }
}

fn choices(given: Vec<Choice>) -> Result<Vec<Choice>, (&'static str, &'static str)> {
    if given.len() > MAX_CHOICES {
        return Err(("choices", "too_many"));
    }
    let mut out: Vec<Choice> = Vec::with_capacity(given.len());
    for c in given {
        let name = c.name.trim().to_owned();
        if name.is_empty() {
            return Err(("choices", "required"));
        }
        if name.chars().count() > 80 {
            return Err(("choices", "too_long"));
        }
        if out.iter().any(|o| o.name.to_lowercase() == name.to_lowercase()) {
            return Err(("choices", "duplicate"));
        }
        if !crate::COLORS.contains(&c.color.as_str()) {
            return Err(("choices", "invalid"));
        }
        let known = !c.id.is_empty()
            && c.id.len() <= 40
            && c.id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && !out.iter().any(|o| o.id == c.id);
        let id = if known { c.id } else { new_choice_id() };
        out.push(Choice {
            id,
            name,
            color: c.color,
        });
    }
    Ok(out)
}

pub(crate) fn new_choice_id() -> String {
    Uuid::new_v4().simple().to_string()[..12].to_owned()
}

/// Whether a formula reads as one and only names what is there. It is computed with values of no meaning, several times:
/// one of them may fall on a division by zero.
fn can_be_computed(formula: &str, keys: &[String]) -> bool {
    [(1.37, 0.61), (0.13, 0.07), (41.0, 3.3)]
        .iter()
        .any(|(from, step)| {
            let scope: BTreeMap<String, f64> = keys
                .iter()
                .enumerate()
                .map(|(i, k)| (k.clone(), from + step * i as f64))
                .collect();
            bragnan_views::formula::compute(formula, &scope).is_some()
        })
}

/// A number as people write it: `1 234,50`, `1,234.50`, `12 %`, `€ 30`.
pub fn number(said: &str) -> Option<f64> {
    let kept: String = said
        .trim()
        .trim_matches(|c: char| !c.is_ascii_digit() && !matches!(c, '-' | '+' | '.' | ','))
        .chars()
        .filter(|c| !matches!(c, ' ' | '\u{a0}' | '\u{202f}' | '\'' | '\u{2019}'))
        .collect();
    let (dot, comma) = (kept.rfind('.'), kept.rfind(','));
    let plain = match (dot, comma) {
        (Some(d), Some(c)) if c > d => kept.replace('.', "").replace(',', "."),
        (Some(_), Some(_)) => kept.replace(',', ""),
        // One comma is a decimal one, unless it stands before exactly three digits and nothing says otherwise.
        (None, Some(c))
            if kept.matches(',').count() == 1
                && (kept.len() - c != 4 || matches!(&kept[..c], "0" | "-0" | "")) =>
        {
            kept.replace(',', ".")
        }
        (None, Some(_)) => kept.replace(',', ""),
        (Some(_), None) if kept.matches('.').count() > 1 => kept.replace('.', ""),
        _ => kept,
    };
    plain.parse::<f64>().ok().filter(|n| n.is_finite())
}

fn yes_or_no(said: &str) -> Option<bool> {
    match said.trim().to_lowercase().as_str() {
        "true" | "yes" | "1" | "x" | "on" | "✓" | "✔" | "☑" => Some(true),
        "false" | "no" | "0" | "off" | "☐" => Some(false),
        _ => None,
    }
}

pub(crate) fn day(said: &str) -> Option<String> {
    let said = said.trim();
    // The day of an instant, as it was written.
    let head = match said.get(10..) {
        Some(rest) if rest.is_empty() || rest.starts_with(['T', ' ']) => said.get(..10)?,
        _ => return None,
    };
    head.parse::<jiff::civil::Date>().ok().map(|d| d.to_string())
}

fn instant(said: &str) -> Option<String> {
    let at = OffsetDateTime::parse(said.trim(), &Rfc3339).ok()?;
    at.to_offset(time::UtcOffset::UTC)
        .replace_nanosecond(0)
        .ok()?
        .format(&Rfc3339)
        .ok()
}

fn is_email(s: &str) -> bool {
    s.len() <= 254
        && !s.contains(char::is_whitespace)
        && s.split_once('@').is_some_and(|(who, at)| {
            !who.is_empty()
                && !at.contains('@')
                && at.contains('.')
                && !at.starts_with('.')
                && !at.ends_with('.')
        })
}

/// A value for `field`, as it is kept; `None` empties the cell. The code of what is wrong otherwise.
pub fn read(field: &Field, given: &Value) -> Result<Option<Value>, &'static str> {
    let options = &field.options;
    let said = match given {
        Value::Null => return Ok(None),
        Value::String(s) if s.trim().is_empty() => return Ok(None),
        Value::Array(a) if a.is_empty() => return Ok(None),
        Value::String(s) => Some(s.as_str()),
        _ => None,
    };
    let text = |max: usize| -> Result<String, &'static str> {
        let s = match given {
            Value::String(s) => s.trim().to_owned(),
            Value::Number(n) => n.to_string(),
            Value::Bool(b) => b.to_string(),
            _ => return Err("invalid"),
        };
        if s.chars().count() > max {
            return Err("too_long");
        }
        if s.contains('\0') {
            return Err("invalid");
        }
        Ok(s)
    };
    let value = match field.kind {
        Kind::Text | Kind::LongText => {
            let s = text(if field.kind == Kind::Text {
                MAX_TEXT
            } else {
                MAX_LONG_TEXT
            })?;
            if looks_like_secret(&s) {
                return Err("contains_secret");
            }
            json!(s)
        }
        Kind::Phone => {
            let s = text(60)?;
            if s.bytes().filter(u8::is_ascii_digit).count() < 3 {
                return Err("invalid");
            }
            json!(s)
        }
        Kind::Email => {
            let s = text(254)?;
            let s = s.strip_prefix("mailto:").unwrap_or(&s);
            if !is_email(s) {
                return Err("invalid");
            }
            json!(s)
        }
        Kind::Url => {
            let s = text(MAX_TEXT)?;
            let low = s.to_ascii_lowercase();
            let s = if low.starts_with("http://") || low.starts_with("https://") {
                s
            } else if !low.contains(':') && low.split('/').next().is_some_and(|h| h.contains('.')) {
                format!("https://{s}")
            } else {
                return Err("invalid");
            };
            if s.contains(char::is_whitespace) {
                return Err("invalid");
            }
            json!(s)
        }
        Kind::Number | Kind::Money => {
            let n = match given {
                Value::Number(n) => n.as_f64(),
                _ => number(said.ok_or("invalid")?),
            };
            json!(n.filter(|n| n.is_finite()).ok_or("invalid")?)
        }
        Kind::Checkbox => match given {
            Value::Bool(b) => json!(b),
            Value::Number(n) => json!(n.as_f64() != Some(0.0)),
            _ => json!(yes_or_no(said.ok_or("invalid")?).ok_or("invalid")?),
        },
        Kind::Date => json!(day(said.ok_or("invalid")?).ok_or("invalid")?),
        Kind::DateTime => json!(instant(said.ok_or("invalid")?).ok_or("invalid")?),
        Kind::Choice => {
            let one = match given {
                Value::Array(a) if a.len() == 1 => a[0].as_str().ok_or("invalid")?,
                _ => said.ok_or("invalid")?,
            };
            json!(options.chosen(one).ok_or("unknown_choice")?.id)
        }
        Kind::Tags => {
            let mut ids: Vec<&str> = Vec::new();
            for one in list(given)? {
                let id = options.chosen(&one).ok_or("unknown_choice")?.id.as_str();
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
            if ids.is_empty() {
                return Ok(None);
            }
            json!(ids)
        }
        Kind::Person | Kind::File | Kind::Row | Kind::Task => {
            let mut ids: Vec<Uuid> = Vec::new();
            for one in list(given)? {
                let id = Uuid::parse_str(one.trim()).map_err(|_| "invalid")?;
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
            if ids.is_empty() {
                return Ok(None);
            }
            json!(ids)
        }
        Kind::Formula => return Err("computed"),
    };
    Ok(Some(value))
}

/// Several values: a list, or a text where commas separate them.
fn list(given: &Value) -> Result<Vec<String>, &'static str> {
    let many: Vec<String> = match given {
        Value::String(s) => s
            .split([',', ';', '\n'])
            .map(|p| p.trim().to_owned())
            .filter(|p| !p.is_empty())
            .collect(),
        Value::Array(a) => a
            .iter()
            .map(|v| v.as_str().map(str::to_owned).ok_or("invalid"))
            .collect::<Result<_, _>>()?,
        _ => return Err("invalid"),
    };
    if many.len() > MAX_MANY {
        return Err("too_many");
    }
    Ok(many)
}

/// The choices a value names that the column does not have yet.
pub(crate) fn missing_choices(field: &Field, given: &Value) -> Vec<String> {
    if !matches!(field.kind, Kind::Choice | Kind::Tags) {
        return Vec::new();
    }
    // A choice is taken whole, with its commas.
    let said = match (field.kind, given) {
        (Kind::Choice, Value::String(s)) => vec![s.trim().to_owned()],
        _ => list(given).unwrap_or_default(),
    };
    said.into_iter()
        .filter(|s| !s.trim().is_empty() && field.options.chosen(s).is_none())
        .collect()
}

/// A value as people read it, without what it names elsewhere (`labels` has those).
pub fn shown(field: &Field, value: &Value, labels: &BTreeMap<Uuid, String>) -> String {
    let many = |of: &dyn Fn(&str) -> String| {
        value
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(of)
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default()
    };
    let choice = |id: &str| {
        field
            .options
            .choice(id)
            .map(|c| c.name.clone())
            .unwrap_or_default()
    };
    match field.kind.shape() {
        Shape::Many if field.kind == Kind::Tags => many(&choice),
        Shape::Many => many(&|id| {
            Uuid::parse_str(id)
                .ok()
                .and_then(|id| labels.get(&id).cloned())
                .unwrap_or_default()
        }),
        Shape::One => value.as_str().map(choice).unwrap_or_default(),
        Shape::Number => value.as_f64().map(|n| rounded(n).to_string()).unwrap_or_default(),
        Shape::Bool => value.as_bool().unwrap_or(false).to_string(),
        Shape::Text | Shape::Day | Shape::Instant => value.as_str().unwrap_or_default().to_owned(),
    }
}

/// A value for a program, written as [`read`] takes it back: the name of a choice, not its id. What it names elsewhere (a person, a
/// file, a row) stays an id.
pub fn plain(field: &Field, value: &Value) -> Value {
    let named = |id: &str| field.options.choice(id).map(|c| Value::String(c.name.clone()));
    match field.kind.shape() {
        Shape::Many if field.kind == Kind::Tags => value
            .as_array()
            .map(|a| a.iter().filter_map(Value::as_str).filter_map(named).collect())
            .unwrap_or_default(),
        Shape::One => value.as_str().and_then(named).unwrap_or_default(),
        Shape::Number => value.as_f64().map(|n| json!(rounded(n))).unwrap_or_default(),
        _ => value.clone(),
    }
}

/// Without the dust of binary fractions (0.1 + 0.2).
fn rounded(n: f64) -> f64 {
    let r = (n * 1e9).round() / 1e9;
    if r.is_finite() { r } else { n }
}

/// The same value for a column of another kind, when it can be one.
pub(crate) fn converted(from: &Field, to: &Field, value: &Value) -> Option<Value> {
    if from.kind == to.kind || (from.kind.names_another() && to.kind == from.kind) {
        return read(to, value).ok().flatten();
    }
    // What it names elsewhere has no meaning there.
    if from.kind.names_another() || to.kind.names_another() {
        return None;
    }
    let said = shown(from, value, &BTreeMap::new());
    read(to, &Value::String(said)).ok().flatten()
}

/// The computed columns of a row, from what the others hold.
pub(crate) fn compute(fields: &[Field], cells: &mut Map<String, Value>) {
    let mut scope: BTreeMap<String, f64> = BTreeMap::new();
    for f in fields.iter().filter(|f| f.kind != Kind::Formula) {
        let n = match f.kind.shape() {
            Shape::Number => cells.get(&f.key).and_then(Value::as_f64),
            Shape::Bool => Some(f64::from(
                cells.get(&f.key).and_then(Value::as_bool).unwrap_or(false),
            )),
            // Days since 1970: a formula tells how many are between two dates.
            Shape::Day => cells
                .get(&f.key)
                .and_then(Value::as_str)
                .and_then(|s| s.parse::<jiff::civil::Date>().ok())
                .map(days),
            Shape::Instant => cells
                .get(&f.key)
                .and_then(Value::as_str)
                .and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok())
                .map(|at| at.unix_timestamp() as f64 / 86_400.0),
            _ => None,
        };
        if let Some(n) = n {
            scope.insert(f.key.clone(), n);
        }
    }
    let mut left: Vec<&Field> = fields.iter().filter(|f| f.kind == Kind::Formula).collect();
    for f in &left {
        cells.remove(&f.key);
    }
    // A formula may use another: each turn computes at least one, or it is over.
    loop {
        let before = left.len();
        left.retain(|f| {
            let source = f.options.formula.as_deref().unwrap_or_default();
            match bragnan_views::formula::compute(source, &scope) {
                Some(n) => {
                    let n = rounded(n);
                    scope.insert(f.key.clone(), n);
                    cells.insert(f.key.clone(), json!(n));
                    false
                }
                None => true,
            }
        });
        if left.is_empty() || left.len() == before {
            return;
        }
    }
}

fn days(d: jiff::civil::Date) -> f64 {
    let epoch = jiff::civil::date(1970, 1, 1);
    (d - epoch).get_days().into()
}

/// What tells two rows apart in a column where a value is there once.
pub(crate) fn unique_mark(field: &Field, value: &Value) -> String {
    let said = match value {
        Value::String(s) => s.trim().to_lowercase(),
        other => other.to_string(),
    };
    format!("{}={said}", field.key)
}

/// What a search finds a row by.
pub(crate) fn words(fields: &[Field], cells: &Map<String, Value>) -> String {
    let mut out = String::new();
    for f in fields {
        if f.kind.names_another() || matches!(f.kind, Kind::Checkbox | Kind::Formula) {
            continue;
        }
        if let Some(v) = cells.get(&f.key) {
            let said = shown(f, v, &BTreeMap::new());
            if !said.is_empty() {
                out.push_str(&said.to_lowercase());
                out.push('\n');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn field(key: &str, kind: Kind, options: Options) -> Field {
        Field {
            id: Uuid::nil(),
            table_id: Uuid::nil(),
            key: key.into(),
            name: key.into(),
            kind,
            options,
            required: false,
            unique: false,
            position: 0.0,
        }
    }

    fn plain(kind: Kind) -> Field {
        field("x", kind, Options::default())
    }

    fn stages() -> Options {
        Options {
            choices: vec![
                Choice {
                    id: "a".into(),
                    name: "Applied".into(),
                    color: "blue".into(),
                },
                Choice {
                    id: "b".into(),
                    name: "Interview, second".into(),
                    color: "green".into(),
                },
            ],
            ..Options::default()
        }
    }

    #[test]
    fn numbers_as_people_write_them() {
        for (said, n) in [
            ("12", 12.0),
            ("1 234,50", 1234.5),
            ("1,234.50", 1234.5),
            ("1.234,50 €", 1234.5),
            ("€ 30", 30.0),
            ("12 %", 12.0),
            ("-3,5", -3.5),
            ("1,234", 1234.0),
            ("1,23", 1.23),
            ("0,125", 0.125),
            ("1.234.567", 1_234_567.0),
            ("1'234.5", 1234.5),
        ] {
            assert_eq!(number(said), Some(n), "{said}");
        }
        for said in ["", "abc", "12 or 13", "--2"] {
            assert_eq!(number(said), None, "{said}");
        }
    }

    #[test]
    fn a_value_is_checked_before_it_is_kept() {
        let ok = |k, v: Value| read(&plain(k), &v).unwrap().unwrap();
        assert_eq!(ok(Kind::Text, json!("  a ")), json!("a"));
        assert_eq!(ok(Kind::Date, json!("2026-12-26T10:00:00Z")), json!("2026-12-26"));
        assert_eq!(
            ok(Kind::DateTime, json!("2026-12-26T10:00:00+02:00")),
            json!("2026-12-26T08:00:00Z")
        );
        assert_eq!(
            ok(Kind::Url, json!("example.org/a")),
            json!("https://example.org/a")
        );
        assert_eq!(ok(Kind::Checkbox, json!("yes")), json!(true));
        assert_eq!(read(&plain(Kind::Text), &json!("  ")).unwrap(), None);
        for (k, v) in [
            (Kind::Date, json!("26/12/2026")),
            (Kind::Date, json!("2026-02-30")),
            (Kind::Url, json!("javascript:alert(1)")),
            (Kind::Url, json!("not a page")),
            (Kind::Email, json!("ada@")),
            (Kind::Phone, json!("call me")),
            (Kind::Number, json!("many")),
            (Kind::Person, json!(["ada"])),
            (Kind::Checkbox, json!("perhaps")),
        ] {
            assert_eq!(read(&plain(k), &v), Err("invalid"), "{v}");
        }
        assert_eq!(
            read(&plain(Kind::Text), &json!("password: hunter22")),
            Err("contains_secret")
        );
        assert_eq!(read(&plain(Kind::Formula), &json!(1)), Err("computed"));
    }

    #[test]
    fn a_choice_is_known_by_its_id_or_its_name() {
        let one = field("stage", Kind::Choice, stages());
        assert_eq!(read(&one, &json!("applied")).unwrap(), Some(json!("a")));
        assert_eq!(read(&one, &json!("Interview, second")).unwrap(), Some(json!("b")));
        assert_eq!(read(&one, &json!("Hired")), Err("unknown_choice"));
        assert_eq!(
            missing_choices(&one, &json!("Hired, at last")),
            ["Hired, at last"]
        );
        let many = field("stage", Kind::Tags, stages());
        assert_eq!(read(&many, &json!("applied, a")).unwrap(), Some(json!(["a"])));
        assert_eq!(missing_choices(&many, &json!("applied, New")), ["New"]);
    }

    #[test]
    fn formulas_use_the_other_columns_and_one_another() {
        let keys: Vec<String> = ["price", "quantity", "total", "sent", "due"]
            .map(str::to_owned)
            .into();
        let formula = |key: &str, f: &str| {
            let options = Options {
                formula: Some(f.into()),
                ..Options::default()
            };
            field(key, Kind::Formula, options.checked(Kind::Formula, &keys).unwrap())
        };
        let fields = [
            formula("vat", "total * 0.2"),
            formula("total", "price * quantity"),
            formula("days", "due - sent"),
            field("price", Kind::Money, Options::default()),
            field("quantity", Kind::Number, Options::default()),
            field("sent", Kind::Date, Options::default()),
            field("due", Kind::Date, Options::default()),
        ];
        let mut cells = json!({ "price": 0.1, "quantity": 3, "sent": "2026-12-26", "due": "2027-01-05" })
            .as_object()
            .unwrap()
            .clone();
        compute(&fields, &mut cells);
        assert_eq!(cells["total"], json!(0.3));
        assert_eq!(cells["vat"], json!(0.06));
        assert_eq!(cells["days"], json!(10.0));
        // Something is missing: nothing is computed, and what was there goes.
        cells.remove("price");
        compute(&fields, &mut cells);
        assert!(!cells.contains_key("total") && !cells.contains_key("vat"));

        for wrong in ["price *", "price * weight", "system('ls')", ""] {
            let options = Options {
                formula: Some(wrong.into()),
                ..Options::default()
            };
            assert!(options.checked(Kind::Formula, &keys).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_column_changes_its_kind_with_what_can_follow() {
        let text = plain(Kind::Text);
        let number = plain(Kind::Number);
        assert_eq!(converted(&text, &number, &json!("12,5")), Some(json!(12.5)));
        assert_eq!(converted(&text, &number, &json!("a dozen")), None);
        assert_eq!(converted(&number, &text, &json!(12.0)), Some(json!("12")));
        let stage = field("x", Kind::Choice, stages());
        assert_eq!(converted(&stage, &text, &json!("a")), Some(json!("Applied")));
    }
}

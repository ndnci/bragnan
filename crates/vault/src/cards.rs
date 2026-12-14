//! Payment cards in the vault (ADR-0054): how their fields are checked and kept, what of them is
//! shown in clear (the brand and the last four digits), and the values filled in a checkout.

use serde_json::{Map, Value, json};
use time::OffsetDateTime;
use zeroize::Zeroizing;

/// The fields of a card item.
pub const FIELDS: &[&str] = &[
    "number",
    "expiry",
    "cvc",
    "holder",
    "address_line1",
    "address_line2",
    "city",
    "postal_code",
    "region",
    "country",
    "notes",
];

/// The fields `browser_act` may fill from a card.
pub const FILLS: &[&str] = &[
    "number",
    "expiry",
    "expiry_month",
    "expiry_year",
    "cvc",
    "holder",
    "address_line1",
    "address_line2",
    "city",
    "postal_code",
    "region",
    "country",
];

/// Whether a run of digits passes the Luhn check.
pub fn luhn(digits: &str) -> bool {
    let mut sum = 0;
    for (i, c) in digits.chars().rev().enumerate() {
        let Some(mut d) = c.to_digit(10) else {
            return false;
        };
        if i % 2 == 1 {
            d *= 2;
            if d > 9 {
                d -= 9;
            }
        }
        sum += d;
    }
    !digits.is_empty() && sum % 10 == 0
}

/// A card number as digits only, when it is one: 12 to 19 digits (spaces and dashes allowed)
/// passing the Luhn check.
pub fn number(s: &str) -> Option<String> {
    let digits: String = s.chars().filter(|c| !matches!(c, ' ' | '-')).collect();
    let ok = (12..=19).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit()) && luhn(&digits);
    ok.then_some(digits)
}

/// An expiry as `MM/YYYY`, from `MM/YY`, `MM/YYYY`, `MM-YYYY`, `YYYY-MM`, `YYYYMM` or `MMYY`.
pub fn expiry(s: &str) -> Option<String> {
    let s = s.trim();
    let parts: Vec<&str> = s.split(['/', '-', '.', ' ']).filter(|p| !p.is_empty()).collect();
    let (month, year) = match parts.as_slice() {
        [a, b] if a.len() == 4 => (*b, *a),
        [a, b] => (*a, *b),
        [one] if one.len() == 6 && one.starts_with("20") => (&one[4..], &one[..4]),
        [one] if one.len() == 4 => (&one[..2], &one[2..]),
        _ => return None,
    };
    let month: u8 = month.parse().ok().filter(|m| (1..=12).contains(m))?;
    if !year.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let year: u16 = match year.len() {
        2 => 2000 + year.parse::<u16>().ok()?,
        4 => year.parse().ok()?,
        _ => return None,
    };
    (2000..=2099)
        .contains(&year)
        .then(|| format!("{month:02}/{year}"))
}

/// Whether a kept expiry (`MM/YYYY`) is past.
pub fn expired(expiry: &str, now: OffsetDateTime) -> bool {
    let Some((m, y)) = expiry.split_once('/') else {
        return false;
    };
    let (Ok(m), Ok(y)) = (m.parse::<u8>(), y.parse::<i32>()) else {
        return false;
    };
    (y, m) < (now.year(), u8::from(now.month()))
}

/// The card's network, from its first digits; `card` when unknown.
pub fn brand(number: &str) -> &'static str {
    let n = |len: usize| number.get(..len).and_then(|p| p.parse::<u32>().ok()).unwrap_or(0);
    match () {
        _ if number.starts_with('4') => "visa",
        _ if (51..=55).contains(&n(2)) || (2221..=2720).contains(&n(4)) => "mastercard",
        _ if n(2) == 34 || n(2) == 37 => "amex",
        _ if n(4) == 6011 || n(2) == 65 || (644..=649).contains(&n(3)) => "discover",
        _ if (3528..=3589).contains(&n(4)) => "jcb",
        _ if n(2) == 36 || n(2) == 38 || n(2) == 39 || (300..=305).contains(&n(3)) => "diners",
        _ if n(2) == 62 => "unionpay",
        _ if n(2) == 50 || (56..=69).contains(&n(2)) => "maestro",
        _ => "card",
    }
}

/// Checks and normalizes the values of a card's fields, in place: the number as digits, the expiry
/// as `MM/YYYY`, the code as digits, the country in capitals. Returns the field in error.
pub fn normalize(fields: &mut Map<String, Value>) -> Result<(), (&'static str, &'static str)> {
    if let Some(Value::String(s)) = fields.get_mut("number") {
        *s = number(s).ok_or(("fields.number", "invalid_card_number"))?;
    }
    if let Some(Value::String(s)) = fields.get_mut("expiry") {
        *s = expiry(s).ok_or(("fields.expiry", "invalid_expiry"))?;
    }
    if let Some(Value::String(s)) = fields.get_mut("cvc") {
        let t = s.trim();
        if !(3..=4).contains(&t.len()) || !t.bytes().all(|b| b.is_ascii_digit()) {
            return Err(("fields.cvc", "invalid_cvc"));
        }
        *s = t.to_owned();
    }
    if let Some(Value::String(s)) = fields.get_mut("country") {
        let t = s.trim().to_ascii_uppercase();
        if t.len() != 2 || !t.bytes().all(|b| b.is_ascii_uppercase()) {
            return Err(("fields.country", "invalid_country"));
        }
        *s = t;
    }
    Ok(())
}

/// What a card shows in clear: `{"brand": …, "last4": …}`, or `None` without a valid number.
pub fn summary(fields: &Map<String, Value>) -> Option<Value> {
    let n = fields.get("number").and_then(Value::as_str).and_then(number)?;
    Some(json!({ "brand": brand(&n), "last4": &n[n.len() - 4..] }))
}

/// The value to fill in a checkout for one of [`FILLS`]: the expiry as `MM/YY`, its month as
/// `MM`, its year as `YYYY`; the others as kept.
pub fn fill(fields: &Map<String, Value>, field: &str) -> Option<Zeroizing<String>> {
    let get = |k: &str| fields.get(k).and_then(Value::as_str).filter(|s| !s.is_empty());
    let value = match field {
        "expiry" | "expiry_month" | "expiry_year" => {
            let e = expiry(get("expiry")?)?;
            let (m, y) = e.split_once('/')?;
            match field {
                "expiry" => format!("{m}/{}", &y[2..]),
                "expiry_month" => m.to_owned(),
                _ => y.to_owned(),
            }
        }
        f if FILLS.contains(&f) => get(f)?.to_owned(),
        _ => return None,
    };
    Some(Zeroizing::new(value))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn numbers_pass_luhn_and_are_kept_as_digits() {
        assert_eq!(number("4111 1111 1111 1111").as_deref(), Some("4111111111111111"));
        assert_eq!(number("5555-5555-5555-4444").as_deref(), Some("5555555555554444"));
        assert_eq!(number("378282246310005").as_deref(), Some("378282246310005"));
        assert!(number("4111 1111 1111 1112").is_none());
        assert!(number("4111").is_none());
        assert!(number("4111a11111111111").is_none());
    }

    #[test]
    fn brands_come_from_the_first_digits() {
        for (n, b) in [
            ("4111111111111111", "visa"),
            ("5555555555554444", "mastercard"),
            ("2223003122003222", "mastercard"),
            ("378282246310005", "amex"),
            ("6011111111111117", "discover"),
            ("3530111333300000", "jcb"),
            ("36227206271667", "diners"),
            ("6200000000000005", "unionpay"),
            ("9999999999999995", "card"),
        ] {
            assert_eq!(brand(n), b, "{n}");
        }
    }

    #[test]
    fn expiries_are_read_in_usual_forms() {
        for s in [
            "12/29",
            "12/2029",
            "12-2029",
            "2029-12",
            "202912",
            "1229",
            " 12 / 29 ",
        ] {
            assert_eq!(expiry(s).as_deref(), Some("12/2029"), "{s}");
        }
        for s in ["13/29", "00/29", "12/1999x", "1", "12/299"] {
            assert!(expiry(s).is_none(), "{s}");
        }
        let now = OffsetDateTime::new_utc(
            time::Date::from_calendar_date(2027, time::Month::March, 10).unwrap(),
            time::Time::MIDNIGHT,
        );
        assert!(expired("02/2027", now));
        assert!(!expired("03/2027", now));
        assert!(!expired("01/2028", now));
    }

    #[test]
    fn fields_are_normalized_and_summarized_without_secrets() {
        let mut f: Map<String, Value> = serde_json::from_value(json!({
            "number": "4111 1111 1111 1111", "expiry": "1/30", "cvc": " 123 ", "country": "fr"
        }))
        .unwrap();
        normalize(&mut f).unwrap();
        assert_eq!(
            Value::Object(f.clone()),
            json!({"number": "4111111111111111", "expiry": "01/2030", "cvc": "123", "country": "FR"})
        );
        assert_eq!(summary(&f).unwrap(), json!({"brand": "visa", "last4": "1111"}));
        for (bad, field) in [
            (json!({"number": "1234"}), "fields.number"),
            (json!({"expiry": "99/99"}), "fields.expiry"),
            (json!({"cvc": "12"}), "fields.cvc"),
            (json!({"country": "France"}), "fields.country"),
        ] {
            let mut m: Map<String, Value> = serde_json::from_value(bad).unwrap();
            assert_eq!(normalize(&mut m).unwrap_err().0, field);
        }
    }

    #[test]
    fn checkout_values_follow_the_field_asked() {
        let f: Map<String, Value> =
            serde_json::from_value(json!({"number": "4111111111111111", "expiry": "01/2030", "cvc": "123"}))
                .unwrap();
        let v = |k: &str| fill(&f, k).map(|z| z.to_string());
        assert_eq!(v("number").as_deref(), Some("4111111111111111"));
        assert_eq!(v("expiry").as_deref(), Some("01/30"));
        assert_eq!(v("expiry_month").as_deref(), Some("01"));
        assert_eq!(v("expiry_year").as_deref(), Some("2030"));
        assert_eq!(v("cvc").as_deref(), Some("123"));
        assert_eq!(v("holder"), None);
        assert_eq!(v("password"), None);
    }
}

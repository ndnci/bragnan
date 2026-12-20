//! Numbers as people of a language write them: `1,200.50`, `1 200,50`, `€34`, `34 €`.

use crate::formula::round;

const NBSP: &str = "\u{a0}";

/// What separates thousands, and the decimals.
fn marks(locale: &str) -> (&'static str, &'static str) {
    match locale {
        "es" | "it" | "de" | "nl" | "pt" | "da" | "az" | "tr" => (".", ","),
        "fr" | "sv" | "nb" | "fi" | "hy" | "ka" | "ru" | "uk" => (NBSP, ","),
        _ => (",", "."),
    }
}

fn symbol(currency: &str) -> Option<&'static str> {
    Some(match currency {
        "EUR" => "€",
        "USD" => "$",
        "GBP" => "£",
        "JPY" | "CNY" => "¥",
        "INR" => "₹",
        "KRW" => "₩",
        "UAH" => "₴",
        "RUB" => "₽",
        "TRY" => "₺",
        "AZN" => "₼",
        "GEL" => "₾",
        "AMD" => "֏",
        _ => return None,
    })
}

fn digits(n: f64, least: usize, most: usize, locale: &str) -> String {
    #[allow(clippy::cast_precision_loss)]
    let text = format!("{:.most$}", round(n.abs(), most as f64));
    let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
    let mut part = part.to_owned();
    while part.len() > least && part.ends_with('0') {
        part.pop();
    }
    let (apart, point) = marks(locale);
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        let left = whole.len() - i;
        // Lakhs and crores: 12,34,567.
        let group = if locale == "hi" && left > 3 {
            (left - 3) % 2 == 0
        } else {
            left.is_multiple_of(3)
        };
        if i > 0 && group {
            out.push_str(apart);
        }
        out.push(c);
    }
    if !part.is_empty() {
        out.push_str(point);
        out.push_str(&part);
    }
    out
}

/// A number with its currency (a code of three letters), `%` or any other unit.
pub fn write(n: f64, unit: Option<&str>, decimals: Option<u64>, locale: &str) -> String {
    let free = if n.abs() >= 1000.0 {
        0
    } else if n.abs() >= 1.0 || n == 0.0 {
        2
    } else {
        4
    };
    let set = decimals.map(|d| usize::try_from(d.min(10)).unwrap_or(10));
    let currency = unit.filter(|u| u.len() == 3 && u.bytes().all(|b| b.is_ascii_uppercase()));
    let (least, most) = match (set, currency) {
        (Some(d), _) => (d, d),
        // A price is written 34 € or 34.50 €, never 34.5 €.
        (None, Some("JPY" | "KRW")) => (0, 0),
        (None, Some(_)) if n.fract() == 0.0 => (0, 0),
        (None, Some(_)) => (2, 2),
        (None, None) => (0, free),
    };
    let number = digits(n, least, most, locale);
    // A rounded zero has no sign.
    let sign = if n < 0.0 && number.bytes().any(|b| b.is_ascii_digit() && b != b'0') {
        "-"
    } else {
        ""
    };
    if let Some(code) = currency {
        let name = symbol(code).unwrap_or(code);
        return match locale {
            "en" | "zh" | "ja" | "ko" | "hi" | "tr" if symbol(code).is_some() => {
                format!("{sign}{name}{number}")
            }
            "nl" => format!("{name}{NBSP}{sign}{number}"),
            _ => format!("{sign}{number}{NBSP}{name}"),
        };
    }
    match unit.map(str::trim).filter(|u| !u.is_empty()) {
        None => format!("{sign}{number}"),
        Some("%") => match locale {
            "tr" => format!("{sign}%{number}"),
            "fr" | "es" | "de" | "sv" | "da" | "nb" | "fi" | "ru" | "hy" => {
                format!("{sign}{number}{NBSP}%")
            }
            _ => format!("{sign}{number}%"),
        },
        Some(unit) => format!("{sign}{number}{NBSP}{unit}"),
    }
}

#[cfg(test)]
mod tests {
    use super::write;

    #[test]
    fn numbers_are_written_as_people_write_them() {
        assert_eq!(write(1_234_567.0, None, None, "en"), "1,234,567");
        assert_eq!(write(1_234_567.0, None, None, "hi"), "12,34,567");
        assert_eq!(write(1234.5, None, Some(2), "fr"), "1\u{a0}234,50");
        assert_eq!(write(0.123_45, None, None, "en"), "0.1235");
        assert_eq!(write(34.0, Some("EUR"), None, "en"), "€34");
        assert_eq!(write(34.5, Some("EUR"), None, "fr"), "34,50\u{a0}€");
        assert_eq!(write(-8.0, Some("CHF"), None, "en"), "-8\u{a0}CHF");
        assert_eq!(write(62.0, Some("%"), None, "fr"), "62\u{a0}%");
        assert_eq!(write(3.0, Some("km"), None, "en"), "3\u{a0}km");
        assert_eq!(write(-0.000_01, None, None, "en"), "0");
    }
}

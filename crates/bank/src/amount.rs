//! Amounts of money, exact: never a floating number.

use std::fmt;

/// Digits kept before and after the point (`numeric(24, 6)` in the database).
const WHOLE: usize = 15;
const DECIMALS: usize = 6;

/// `-1234.5`: a sign, digits, and a point only when digits follow it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Amount(String);

impl Amount {
    /// As services write it: `1.23`, `-05.50`, `+3`.
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        let (negative, digits) = match s.strip_prefix(['-', '\u{2212}']) {
            Some(rest) => (true, rest),
            None => (false, s.strip_prefix('+').unwrap_or(s)),
        };
        let (whole, decimals) = digits.split_once('.').unwrap_or((digits, ""));
        if whole.is_empty() && decimals.is_empty() {
            return None;
        }
        if !whole.chars().chain(decimals.chars()).all(|c| c.is_ascii_digit()) {
            return None;
        }
        let whole = whole.trim_start_matches('0');
        let decimals = decimals.trim_end_matches('0');
        if whole.len() > WHOLE || decimals.len() > DECIMALS {
            return None;
        }
        let whole = if whole.is_empty() { "0" } else { whole };
        let zero = whole == "0" && decimals.is_empty();
        let sign = if negative && !zero { "-" } else { "" };
        Some(Amount(if decimals.is_empty() {
            format!("{sign}{whole}")
        } else {
            format!("{sign}{whole}.{decimals}")
        }))
    }

    /// As people and banks write it in a file: `1 234,56 €`, `1.234,56`, `(12.30)`, `12.30-`. `comma`: the decimals of this
    /// file come after a comma.
    pub fn read(s: &str, comma: bool) -> Option<Self> {
        let s = s.trim();
        let negative = s.contains(['-', '\u{2212}', '(']);
        // A word is no amount; a currency may be beside it.
        if s.chars().filter(|c| c.is_alphabetic()).count() > 3 {
            return None;
        }
        let point = if comma { ',' } else { '.' };
        let mut out = String::new();
        for c in s.chars() {
            if c.is_ascii_digit() {
                out.push(c);
            } else if c == point {
                // Two of them: these were thousands.
                if out.contains('.') {
                    return None;
                }
                out.push('.');
            }
        }
        if !out.chars().any(|c| c.is_ascii_digit()) {
            return None;
        }
        Amount::parse(&format!("{}{out}", if negative { "-" } else { "" }))
    }

    /// The same amount, taken out.
    pub fn out(&self) -> Self {
        if self.0 == "0" || self.0.starts_with('-') {
            self.clone()
        } else {
            Amount(format!("-{}", self.0))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Amount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Whether the decimals of these amounts come after a comma: `12,30` says so, `1.234` alone does not.
pub fn with_commas<'a>(amounts: impl Iterator<Item = &'a str>) -> bool {
    let (mut commas, mut points) = (0, 0);
    for a in amounts {
        let Some(at) = a.rfind([',', '.']) else {
            continue;
        };
        let after = a[at + 1..].chars().filter(char::is_ascii_digit).count();
        let both = a.contains(',') && a.contains('.');
        // Three digits after a mark that is alone are thousands as often as decimals.
        if after == 3 && !both {
            continue;
        }
        if a[at..].starts_with(',') {
            commas += 1;
        } else {
            points += 1;
        }
    }
    commas > points
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn amounts_of_services_are_exact() {
        for (said, kept) in [
            ("1.23", "1.23"),
            ("-05.50", "-5.5"),
            ("+3", "3"),
            ("-0.00", "0"),
            (".5", "0.5"),
            ("113845.51", "113845.51"),
        ] {
            assert_eq!(Amount::parse(said).unwrap().as_str(), kept);
        }
        for bad in ["", "-", "1,5", "1e5", "NaN", "1.2.3", "1234567890123456"] {
            assert_eq!(Amount::parse(bad), None, "{bad}");
        }
        assert_eq!(Amount::parse("12.5").unwrap().out().as_str(), "-12.5");
        assert_eq!(Amount::parse("-12.5").unwrap().out().as_str(), "-12.5");
    }

    #[test]
    fn amounts_of_files_are_read_as_their_country_writes_them() {
        for (said, comma, kept) in [
            ("1 234,56 €", true, "1234.56"),
            ("1\u{202f}234,56", true, "1234.56"),
            ("-1.234,56", true, "-1234.56"),
            ("1,234.56", false, "1234.56"),
            ("(12.30)", false, "-12.3"),
            ("12.30-", false, "-12.3"),
            ("EUR 5,00", true, "5"),
            ("$ -7.10", false, "-7.1"),
        ] {
            assert_eq!(Amount::read(said, comma).unwrap().as_str(), kept, "{said}");
        }
        assert_eq!(Amount::read("Balance", false), None);
        assert_eq!(Amount::read("", false), None);
        assert!(with_commas(["12,30", "1.234,00", "5"].into_iter()));
        assert!(!with_commas(["12.30", "1,234.00", "1,234"].into_iter()));
    }
}

//! The calculator of an answer: what `= price * people` is worth. Arithmetic and a fixed list of
//! functions, nothing that is run. The same language as `packages/client/src/formula.ts`, checked on
//! the same examples (`contracts/answer-formulas.json`).

use std::collections::BTreeMap;

use serde_json::Value;

pub type Scope = BTreeMap<String, f64>;

const MAX_LENGTH: usize = 500;
const MAX_DEPTH: usize = 40;
/// Two-character marks first: `<=` is not `<` then `=`.
const MARKS: &[&str] = &[
    "<=", ">=", "==", "!=", "&&", "||", "-", "+", "*", "/", "^", "%", "(", ")", "<", ">", ",", "?", ":",
];
/// From the loosest to the tightest.
const RANKS: &[&[&str]] = &[
    &["||"],
    &["&&"],
    &["<", "<=", ">", ">=", "==", "!="],
    &["+", "-"],
    &["*", "/", "%"],
];

#[derive(Debug, Clone, PartialEq)]
enum Token<'a> {
    Number(f64),
    Name(&'a str),
    Mark(&'static str),
}

fn tokens(text: &str) -> Option<Vec<Token<'_>>> {
    let mut out = Vec::new();
    let mut rest = text.trim_start();
    while let Some(first) = rest.chars().next() {
        let after = rest.chars().nth(1);
        let taken = if first.is_ascii_digit() || (first == '.' && after.is_some_and(|c| c.is_ascii_digit())) {
            let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
            let mut end = digits(rest);
            if rest[end..].starts_with('.') {
                end += 1 + digits(&rest[end + 1..]);
            }
            if rest[end..].starts_with(['e', 'E']) {
                let sign = usize::from(rest[end + 1..].starts_with(['+', '-']));
                let power = digits(&rest[end + 1 + sign..]);
                if power > 0 {
                    end += 1 + sign + power;
                }
            }
            out.push(Token::Number(rest[..end].parse().ok()?));
            end
        } else if first.is_ascii_alphabetic() || first == '_' {
            let end = rest
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
                .count();
            out.push(Token::Name(&rest[..end]));
            end
        } else {
            let mark = MARKS.iter().find(|m| rest.starts_with(**m))?;
            out.push(Token::Mark(mark));
            mark.len()
        };
        rest = rest[taken..].trim_start();
    }
    Some(out)
}

struct Reader<'a> {
    tokens: Vec<Token<'a>>,
    at: usize,
    depth: usize,
    scope: &'a Scope,
}

impl<'a> Reader<'a> {
    fn eat(&mut self, mark: &str) -> bool {
        let found = matches!(self.tokens.get(self.at), Some(Token::Mark(m)) if *m == mark);
        self.at += usize::from(found);
        found
    }

    fn deeper(&mut self, read: impl FnOnce(&mut Self) -> Option<f64>) -> Option<f64> {
        self.depth += 1;
        let value = (self.depth <= MAX_DEPTH).then(|| read(self)).flatten();
        self.depth -= 1;
        value
    }

    fn choice(&mut self) -> Option<f64> {
        self.deeper(|r| {
            let test = r.ranked(0)?;
            if !r.eat("?") {
                return Some(test);
            }
            let yes = r.choice()?;
            if !r.eat(":") {
                return None;
            }
            let no = r.choice()?;
            Some(if test != 0.0 { yes } else { no })
        })
    }

    fn ranked(&mut self, rank: usize) -> Option<f64> {
        let Some(marks) = RANKS.get(rank) else {
            return self.signed();
        };
        let mut left = self.ranked(rank + 1)?;
        while let Some(Token::Mark(mark)) = self.tokens.get(self.at)
            && marks.contains(mark)
        {
            let mark = *mark;
            self.at += 1;
            let right = self.ranked(rank + 1)?;
            left = apply(mark, left, right);
        }
        Some(left)
    }

    fn signed(&mut self) -> Option<f64> {
        if self.eat("-") {
            return self.deeper(Self::signed).map(|n| -n);
        }
        if self.eat("+") {
            return self.deeper(Self::signed);
        }
        let base = self.value()?;
        if !self.eat("^") {
            return Some(base);
        }
        Some(base.powf(self.deeper(Self::signed)?))
    }

    fn value(&mut self) -> Option<f64> {
        let token = self.tokens.get(self.at)?.clone();
        self.at += 1;
        match token {
            Token::Number(n) => Some(n),
            Token::Mark("(") => {
                let inside = self.choice()?;
                self.eat(")").then_some(inside)
            }
            Token::Mark(_) => None,
            Token::Name(name) if !self.eat("(") => self.scope.get(name).copied().or(match name {
                "pi" => Some(std::f64::consts::PI),
                "e" => Some(std::f64::consts::E),
                _ => None,
            }),
            Token::Name(name) => {
                let mut given = Vec::new();
                if !self.eat(")") {
                    given.push(self.choice()?);
                    while self.eat(",") {
                        given.push(self.choice()?);
                    }
                    if !self.eat(")") {
                        return None;
                    }
                }
                call(name, &given)
            }
        }
    }
}

fn apply(mark: &str, a: f64, b: f64) -> f64 {
    let truth = |t: bool| f64::from(u8::from(t));
    #[allow(clippy::float_cmp)] // `==` of the formula is this one
    match mark {
        "||" => truth(a != 0.0 || b != 0.0),
        "&&" => truth(a != 0.0 && b != 0.0),
        "<" => truth(a < b),
        "<=" => truth(a <= b),
        ">" => truth(a > b),
        ">=" => truth(a >= b),
        "==" => truth(a == b),
        "!=" => truth(a != b),
        "+" => a + b,
        "-" => a - b,
        "*" => a * b,
        "/" => a / b,
        _ => modulo(a, b),
    }
}

fn modulo(a: f64, b: f64) -> f64 {
    a - b * (a / b).floor()
}

/// Half away from zero, as people round.
pub(crate) fn round(x: f64, digits: f64) -> f64 {
    let p = 10f64.powf(digits.trunc().clamp(0.0, 12.0));
    x.signum() * (x.abs() * p + 0.5 + 1e-9).floor() / p
}

fn call(name: &str, x: &[f64]) -> Option<f64> {
    let many = (1..=20).contains(&x.len());
    Some(match (name, x) {
        ("min", _) if many => x.iter().copied().fold(f64::INFINITY, f64::min),
        ("max", _) if many => x.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        ("sum", _) if many => x.iter().sum(),
        #[allow(clippy::cast_precision_loss)] // twenty at most
        ("avg", _) if many => x.iter().sum::<f64>() / x.len() as f64,
        ("round", [x]) => round(*x, 0.0),
        ("round", [x, digits]) => round(*x, *digits),
        ("floor", [x]) => x.floor(),
        ("ceil", [x]) => x.ceil(),
        ("abs", [x]) => x.abs(),
        ("sqrt", [x]) => x.sqrt(),
        ("pow", [a, b]) => a.powf(*b),
        ("mod", [a, b]) => modulo(*a, *b),
        ("exp", [x]) => x.exp(),
        ("ln", [x]) => x.ln(),
        ("log", [x]) => x.log10(),
        ("sin", [x]) => x.sin(),
        ("cos", [x]) => x.cos(),
        ("tan", [x]) => x.tan(),
        ("if", [test, yes, no]) => {
            if *test != 0.0 {
                *yes
            } else {
                *no
            }
        }
        ("pmt", [rate, n, amount]) => {
            if *rate == 0.0 {
                amount / n
            } else {
                (amount * rate) / (1.0 - (1.0 + rate).powf(-n))
            }
        }
        _ => return None,
    })
}

/// A formula with these values; `None` when it cannot be read or computed.
pub fn compute(source: &str, scope: &Scope) -> Option<f64> {
    let text = source.trim();
    let text = text.strip_prefix('=').unwrap_or(text);
    if text.len() > MAX_LENGTH {
        return None;
    }
    let mut reader = Reader {
        tokens: tokens(text)?,
        at: 0,
        depth: 0,
        scope,
    };
    let n = reader.choice()?;
    (reader.at == reader.tokens.len() && n.is_finite()).then_some(n)
}

/// What a value of an answer is worth: a number as it is, a formula with these values.
pub fn value_of(value: &Value, scope: &Scope) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64().filter(|n| n.is_finite()),
        Value::String(s) if !s.trim().is_empty() => compute(s, scope),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn computes_what_the_apps_compute() {
        let shared: Value =
            serde_json::from_str(include_str!("../../../contracts/answer-formulas.json")).unwrap();
        let cases = shared["cases"].as_array().unwrap();
        assert!(cases.len() > 30);
        for case in cases {
            let scope: Scope = serde_json::from_value(case[1].clone()).unwrap();
            let got = value_of(&case[0], &scope);
            match case[2].as_f64() {
                Some(want) => assert!(
                    got.is_some_and(|n| (n - want).abs() < 1e-9 * want.abs().max(1.0)),
                    "{case}: {got:?}"
                ),
                None => assert_eq!(got, None, "{case}"),
            }
        }
        assert_eq!(compute(&"(".repeat(400), &Scope::new()), None);
        assert_eq!(compute(&"-".repeat(400), &Scope::new()), None);
    }
}

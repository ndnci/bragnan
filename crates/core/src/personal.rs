// cspell:ignore Lilas Lovelaces unspaced
//! Personal data put aside before a text leaves, and put back in what comes in return (ADR-0197): email addresses,
//! phone numbers, bank accounts, payment cards, and the words a person chose, such as names.
//!
//! Each value gets a stand-in that says what it is, always the same within one [`Aside`]: a model can still tell two
//! people apart and write to the right one. Nothing is kept: the stand-ins are given again in the same order the
//! next time the same text leaves.

use std::collections::HashMap;

/// Stand-ins of one kind; what comes after is hidden for good.
const MOST: usize = 999;
/// Shorter words would hide half of a text.
pub const SHORTEST_WORD: usize = 2;
pub const LONGEST_WORD: usize = 80;
pub const MOST_WORDS: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Kind {
    Email,
    Phone,
    Account,
    Card,
    Word,
}

impl Kind {
    fn stand_in(self, n: usize) -> String {
        match self {
            Kind::Email => format!("person{n:03}@masked.invalid"),
            // No country has this code.
            Kind::Phone => format!("+999000000{n:03}"),
            Kind::Account => format!("IBAN-{n:03}"),
            Kind::Card => format!("CARD-{n:03}"),
            Kind::Word => format!("Masked-{n:03}"),
        }
    }
}

/// Words of the person. A name is only found as it is written: "Rose" is one, "a rose" is not.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Word {
    signs: Vec<char>,
    as_written: bool,
}

/// What was put aside, and what stands for it.
#[derive(Debug, Clone, Default)]
pub struct Aside {
    /// The longest first.
    words: Vec<Word>,
    given: HashMap<String, String>,
    count: HashMap<Kind, usize>,
    /// The stand-ins, and the value of each.
    back: Vec<(String, String)>,
}

fn lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

impl Aside {
    /// `words` are found whatever their capitals, `names` as they are written.
    pub fn new(words: &[String], names: &[String]) -> Self {
        let chosen = words.iter().map(|w| (w.to_lowercase(), false));
        let mut words: Vec<Word> = chosen
            .chain(names.iter().map(|n| (n.clone(), true)))
            .map(|(w, as_written)| Word {
                signs: w.trim().chars().collect(),
                as_written,
            })
            .filter(|w| w.signs.len() >= SHORTEST_WORD)
            .collect();
        words.sort_by_key(|w| std::cmp::Reverse(w.signs.len()));
        Self {
            words,
            ..Self::default()
        }
    }

    fn put(&mut self, kind: Kind, value: String) -> String {
        if let Some(known) = self.given.get(&value) {
            return known.clone();
        }
        let n = self.count.entry(kind).or_default();
        if *n >= MOST {
            return "[hidden]".into();
        }
        *n += 1;
        let stand_in = kind.stand_in(*n);
        // As a model may write it in an address, or as people write a number.
        match kind {
            Kind::Email => self
                .back
                .push((stand_in.replace('@', "%40"), value.replace('@', "%40"))),
            Kind::Phone => {
                self.back.push((format!("+999 000 000 {n:03}"), value.clone()));
                self.back.push((
                    stand_in.trim_start_matches('+').to_owned(),
                    value.trim_start_matches('+').to_owned(),
                ));
            }
            _ => {}
        }
        self.back.push((stand_in.clone(), value.clone()));
        self.given.insert(value, stand_in.clone());
        stand_in
    }

    /// `text` with a stand-in for each personal value.
    pub fn hide(&mut self, text: &str) -> String {
        let chars: Vec<char> = text.chars().collect();
        let mut out = String::with_capacity(text.len());
        let mut i = 0;
        while i < chars.len() {
            let found = (i == 0 || !joined(chars[i - 1]))
                .then(|| {
                    email(&chars, i)
                        .map(|n| (Kind::Email, n))
                        .or_else(|| account(&chars, i).map(|n| (Kind::Account, n)))
                        .or_else(|| number(&chars, i))
                })
                .flatten()
                .or_else(|| self.word(&chars, i).map(|n| (Kind::Word, n)));
            match found {
                Some((kind, length)) => {
                    out.push_str(&self.put(kind, chars[i..i + length].iter().collect()));
                    i += length;
                }
                None => {
                    out.push(chars[i]);
                    i += 1;
                }
            }
        }
        out
    }

    /// The length of a word of the person that begins at `i`.
    fn word(&self, chars: &[char], i: usize) -> Option<usize> {
        if i > 0 && one_word(chars[i - 1], chars[i]) {
            return None;
        }
        self.words
            .iter()
            .map(|w| (w, i + w.signs.len()))
            .find(|(w, end)| {
                chars.len() >= *end
                    && chars[i..]
                        .iter()
                        .zip(&w.signs)
                        .all(|(c, sign)| c == sign || (!w.as_written && lower(*c) == *sign))
                    && !chars.get(*end).is_some_and(|c| one_word(chars[*end - 1], *c))
            })
            .map(|(w, _)| w.signs.len())
    }

    pub fn is_empty(&self) -> bool {
        self.back.is_empty()
    }

    /// `text` with each value back in its place.
    pub fn show(&self, text: &str) -> String {
        let mut back = Back::new(self);
        let mut out = back.push(text);
        out.push_str(&back.end());
        out
    }
}

/// Puts the values back in a text that comes in pieces: a stand-in may be cut between two of them.
#[derive(Debug, Clone)]
pub struct Back {
    of: Vec<(String, String)>,
    held: String,
}

impl Back {
    pub fn new(aside: &Aside) -> Self {
        Self {
            of: aside.back.clone(),
            held: String::new(),
        }
    }

    /// What can be shown so far.
    pub fn push(&mut self, piece: &str) -> String {
        if self.of.is_empty() {
            return piece.to_owned();
        }
        self.held.push_str(piece);
        let (mut out, mut at) = (String::with_capacity(self.held.len()), 0);
        while let Some(c) = self.held[at..].chars().next() {
            let rest = &self.held[at..];
            let begins =
                |(s, _): &&(String, String)| rest.get(..s.len()).is_some_and(|r| r.eq_ignore_ascii_case(s));
            let may_begin =
                |(s, _): &(String, String)| s.get(..rest.len()).is_some_and(|s| s.eq_ignore_ascii_case(rest));
            if let Some((stand_in, value)) = self.of.iter().find(begins) {
                out.push_str(value);
                at += stand_in.len();
            } else if self.of.iter().any(may_begin) {
                break;
            } else {
                out.push(c);
                at += c.len_utf8();
            }
        }
        self.held.drain(..at);
        out
    }

    /// What was held, once nothing more comes.
    pub fn end(&mut self) -> String {
        std::mem::take(&mut self.held)
    }
}

/// Part of a longer word, of an address or of a reference: what follows is not a value of its own.
fn joined(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '%' | '+')
}

/// Whether two signs beside each other belong to one word. Some languages put no space between theirs, or join
/// what follows a name to it.
fn one_word(a: char, b: char) -> bool {
    let unspaced = |c: char| matches!(u32::from(c), 0x0E00..=0x0EFF | 0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0x2_0000..=0x3_FFFF);
    a.is_alphanumeric() && b.is_alphanumeric() && !unspaced(a) && !unspaced(b)
}

/// An email address, also as it is written in the address of a page (`ada%40example.test`).
fn email(chars: &[char], i: usize) -> Option<usize> {
    let name = |c: &char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-');
    let before = chars[i..].iter().take(65).take_while(|c| name(c)).count();
    let from = i
        + before
        + match chars.get(i + before..)? {
            ['@', ..] => 1,
            ['%', '4', '0', ..] => 3,
            _ => return None,
        };
    if !(1..=64).contains(&before) {
        return None;
    }
    let mut host = chars[from..]
        .iter()
        .take(255)
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
        .count();
    // The end of a sentence.
    while host > 0 && matches!(chars[from + host - 1], '.' | '-') {
        host -= 1;
    }
    let host: String = chars[from..from + host].iter().collect();
    let (_, last) = host.rsplit_once('.')?;
    (last.len() >= 2 && last.chars().all(|c| c.is_ascii_alphabetic())).then_some(from - i + host.len())
}

/// A bank account number (IBAN), written together or in groups of four, whose check digits are right.
fn account(chars: &[char], i: usize) -> Option<usize> {
    let at = |n: usize| chars.get(i + n).copied().unwrap_or(' ');
    if !(at(0).is_ascii_uppercase()
        && at(1).is_ascii_uppercase()
        && at(2).is_ascii_digit()
        && at(3).is_ascii_digit())
    {
        return None;
    }
    let (mut found, mut signs, mut length) = (None, Vec::new(), 0);
    while signs.len() < 34 {
        let c = at(length);
        let grouped = c == ' ' && signs.len().is_multiple_of(4) && at(length + 1).is_ascii_alphanumeric();
        if c.is_ascii_uppercase() || c.is_ascii_digit() {
            signs.push(c);
        } else if !grouped {
            break;
        }
        length += 1;
        if signs.len() >= 15 && !at(length).is_ascii_alphanumeric() && checks(&signs) {
            found = Some(length);
        }
    }
    found
}

fn checks(signs: &[char]) -> bool {
    signs[4..]
        .iter()
        .chain(&signs[..4])
        .filter_map(|c| c.to_digit(36))
        .fold(0, |rest, d| (rest * if d > 9 { 100 } else { 10 } + d) % 97)
        == 1
}

/// The number of a payment card, or a phone number: what begins with `+`, or is written as people do.
fn number(chars: &[char], i: usize) -> Option<(Kind, usize)> {
    let plus = chars[i] == '+';
    let from = i + usize::from(plus);
    if !chars
        .get(from)
        .is_some_and(|c| c.is_ascii_digit() || (!plus && *c == '('))
    {
        return None;
    }
    let (mut digits, mut groups, mut apart) = (Vec::new(), vec![0usize], None::<char>);
    let (mut at, mut length, mut alike) = (from, 0, true);
    while let Some(&c) = chars.get(at) {
        let next = chars.get(at + 1).copied().unwrap_or(' ');
        at += 1;
        if let Some(d) = c.to_digit(10) {
            digits.push(d);
            length = at - i;
            if let Some(last) = groups.last_mut() {
                *last += 1;
            }
        } else if matches!(c, ' ' | '-' | '.') && next.is_ascii_digit() {
            alike &= apart.is_none_or(|a| a == c);
            apart = Some(c);
            groups.push(0);
        } else if !(matches!(c, '(' | ')') || (c == ' ' && next == '(')) {
            break;
        }
    }
    // More digits than a number has: a list, or a reference.
    if chars
        .get(i + length)
        .is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '/' | '@' | ':'))
    {
        return None;
    }
    if !plus && crate::redact::is_card(&digits) {
        return Some((Kind::Card, length));
    }
    let bracket = chars[from] == '(';
    let phone = if plus {
        (8..=15).contains(&digits.len())
    } else if digits.first() == Some(&0) {
        // 06 12 34 56 78, 0612345678, 0033612345678.
        let abroad = digits.starts_with(&[0, 0]) && (11..=17).contains(&digits.len());
        (abroad || (9..=11).contains(&digits.len()))
            && alike
            && groups[1..].iter().all(|g| (2..=4).contains(g))
    } else {
        // 415-555-0100, (415) 555-0100.
        digits.len() == 10 && (bracket || (alike && groups == [3, 3, 4]))
    };
    phone.then_some((Kind::Phone, length))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hidden(text: &str) -> String {
        Aside::new(&[], &[]).hide(text)
    }

    #[test]
    fn each_kind_of_value_gets_its_stand_in() {
        for (text, expected) in [
            ("Write to ada@example.test.", "Write to person001@masked.invalid."),
            ("<Ada+x@mail.example.test>", "<person001@masked.invalid>"),
            ("Call +33 6 12 34 56 78 now", "Call +999000000001 now"),
            ("06 12 34 56 78", "+999000000001"),
            ("tel:0612345678", "tel:+999000000001"),
            ("(415) 555-0100", "+999000000001"),
            ("415-555-0100, please", "+999000000001, please"),
            ("GB82 WEST 1234 5698 7654 32", "IBAN-001"),
            ("FR1420041010050500013M02606 ok", "IBAN-001 ok"),
            ("4111 1111 1111 1111", "CARD-001"),
            ("(+33 (0)6 12 34 56 78)", "(+999000000001)"),
            ("0033612345678 (home)", "+999000000001 (home)"),
            (
                "https://a.test/?to=ada%40example.test&x",
                "https://a.test/?to=person001@masked.invalid&x",
            ),
        ] {
            assert_eq!(hidden(text), expected, "{text}");
        }
    }

    #[test]
    fn what_is_not_personal_stays() {
        for text in [
            "2026-12-26 at 10:30, version 1.24.3",
            "02-03-2026 and 01.02.2026",
            "order 12345678901234, total 1 250 000",
            "commit 9fceb02d0ae598e95dc970b74767f19372d61af8",
            "https://example.test/a/0612345678/b",
            "0190a3c4-0612-7345-8678-0123456789ab",
            "@ada, a@b, user@localhost",
            "GB82 WEST 1234 5698 7654 33",
        ] {
            assert_eq!(hidden(text), text);
        }
    }

    #[test]
    fn the_words_of_the_person_are_whole_words_whatever_their_capitals() {
        let words = ["Lovelace", "Ada Lovelace", "rue des Lilas"].map(String::from);
        let mut a = Aside::new(&words, &[]);
        let out = a.hide("Ada Lovelace, 3 Rue des Lilas. LOVELACE wrote to Lovelaces; Ada Lovelace again.");
        assert_eq!(
            out,
            "Masked-001, 3 Masked-002. Masked-003 wrote to Lovelaces; Masked-001 again."
        );
        assert_eq!(
            a.show(&out),
            "Ada Lovelace, 3 Rue des Lilas. LOVELACE wrote to Lovelaces; Ada Lovelace again."
        );
    }

    #[test]
    fn a_name_is_found_as_it_is_written_in_every_script() {
        let of = |names: &[&str], text: &str| {
            let names: Vec<String> = names.iter().map(|n| (*n).to_owned()).collect();
            Aside::new(&[], &names).hide(text)
        };
        assert_eq!(
            of(&["Rose"], "Rose has a rose, Rose-Marie too"),
            "Masked-001 has a rose, Masked-001-Marie too"
        );
        assert_eq!(
            of(&["\u{674e}\u{96f7}"], "\u{6211}\u{53eb}\u{674e}\u{96f7}\u{3002}"),
            "\u{6211}\u{53eb}Masked-001\u{3002}"
        );
        assert_eq!(
            of(
                &["\u{410}\u{434}\u{430}"],
                "\u{410}\u{434}\u{430}, \u{410}\u{434}\u{430}\u{43c}"
            ),
            "Masked-001, \u{410}\u{434}\u{430}\u{43c}"
        );
    }

    #[test]
    fn a_stand_in_written_another_way_is_put_back_too() {
        let mut a = Aside::new(&["Lovelace".into()], &[]);
        a.hide("ada@example.test, +33612345678, Lovelace");
        assert_eq!(
            a.show("mailto:Person001%40masked.invalid, +999 000 000 001, wa.me/999000000001, MASKED-001"),
            "mailto:ada%40example.test, +33612345678, wa.me/33612345678, Lovelace"
        );
    }

    #[test]
    fn what_comes_back_in_pieces_is_put_right() {
        let mut a = Aside::new(&[], &[]);
        a.hide("ada@example.test and eve@example.test, +33612345678");
        let answer = "Sent to person002@masked.invalid (+999000000001). Another person, person1.";
        assert_eq!(
            a.show(answer),
            "Sent to eve@example.test (+33612345678). Another person, person1."
        );
        for size in 1..9 {
            let mut back = Back::new(&a);
            let chars: Vec<char> = answer.chars().collect();
            let mut out: String = chars
                .chunks(size)
                .map(|c| back.push(&c.iter().collect::<String>()))
                .collect();
            out.push_str(&back.end());
            assert_eq!(out, a.show(answer), "{size}");
        }
    }

    #[test]
    fn the_same_text_gets_the_same_stand_ins() {
        let text = "ada@example.test, eve@example.test, ada@example.test";
        assert_eq!(hidden(text), hidden(text));
        assert_eq!(
            hidden(text),
            "person001@masked.invalid, person002@masked.invalid, person001@masked.invalid"
        );
    }
}

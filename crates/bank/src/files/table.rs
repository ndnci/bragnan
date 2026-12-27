// cspell:ignore BOULANGERIE Bedrag Betrag Brot Buchungstag Bäcker Crédit Débit Empfänger Libellé Naam
// cspell:ignore Omschrijving SALAIRE Solde Verwendungszweck Werkgever abono aciklama auftraggeber ausgang
// cspell:ignore avere bedrag beguenstigter belastung belob belop belopp beneficia betrag bogforingsdato
// cspell:ignore bokforingsdag buchungsdatum buchungstag buchungstext concepto contrepartie crdt credito dbit
// cspell:ignore debito descri destinat eingang empfanger fecha gutschrift haben importe importo kirjauspaiva
// cspell:ignore libelle maara mededeling modtager montant montante mottagare naam omschrijving opération
// cspell:ignore ordenante quantia saaja soll tarih tekst tutar umsatz verwendungszweck viesti
// cspell:ignore zahlungsempfanger дата назначение призначення сума сумма
//! A table (CSV): no two banks write the same one. What each column is gets guessed from its title and from what is in it, and the
//! person corrects it.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use time::{Date, Month};
use utoipa::ToSchema;

use crate::amount::with_commas;
use crate::{Amount, Line, MAX_LINES, name_lines, text};

/// Columns looked at.
const MAX_COLUMNS: usize = 60;
/// Lines before the titles: some banks begin with the name of the account.
const PREAMBLE: usize = 30;

/// The order of a date.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
#[schema(as = StatementDates)]
pub enum Dates {
    /// Year, month, day.
    Ymd,
    /// Day, month, year.
    Dmy,
    /// Month, day, year.
    Mdy,
}

/// What each column is, from 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = StatementColumns)]
pub struct Columns {
    pub date: usize,
    pub dates: Dates,
    /// The amount with its sign, or none when what goes out and what comes in have a column each.
    pub amount: Option<usize>,
    /// The column that says which way an amount without a sign went, in a word (`Debit`, `Credit`).
    pub way: Option<usize>,
    pub out: Option<usize>,
    /// The other of the two.
    #[serde(rename = "in")]
    pub into: Option<usize>,
    pub who: Option<usize>,
    pub what: Option<usize>,
}

pub struct Table {
    pub titles: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

/// The rows of a file, from its titles on. `None` when it is no table.
pub fn table(source: &str) -> Option<Table> {
    let mark = separator(source)?;
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(mark)
        .trim(csv::Trim::All)
        .from_reader(source.as_bytes());
    let mut rows: Vec<Vec<String>> = reader
        .records()
        .take(MAX_LINES + PREAMBLE)
        .filter_map(Result::ok)
        .map(|r| {
            r.iter()
                .take(MAX_COLUMNS)
                .map(|c| text(c, 500).unwrap_or_default())
                .collect::<Vec<_>>()
        })
        .filter(|r| r.iter().any(|c| !c.is_empty()))
        .collect();
    let titles = rows.iter().take(PREAMBLE).position(|r| {
        let known = r.iter().filter(|c| What::of(c).is_some()).count();
        known >= 2 && !r.iter().any(|c| dates_of(c).is_some())
    });
    let titles = match titles {
        Some(at) => {
            let titles = rows[at].clone();
            rows.drain(..=at);
            titles
        }
        // No titles: the columns are named by their place.
        None => {
            let first = rows
                .iter()
                .position(|r| r.iter().any(|c| dates_of(c).is_some()))?;
            rows.drain(..first);
            let wide = rows.iter().map(Vec::len).max()?;
            vec![String::new(); wide]
        }
    };
    (titles.len() >= 2 && !rows.is_empty()).then_some(Table { titles, rows })
}

/// The mark that cuts the most lines into the same number of cells.
fn separator(source: &str) -> Option<u8> {
    let lines: Vec<&str> = source.lines().filter(|l| !l.trim().is_empty()).take(60).collect();
    b";\t,|"
        .iter()
        .copied()
        .filter_map(|mark| {
            let mut counts: HashMap<usize, usize> = HashMap::new();
            for l in &lines {
                let mut quoted = false;
                let n = l
                    .bytes()
                    .filter(|b| {
                        if *b == b'"' {
                            quoted = !quoted;
                        }
                        *b == mark && !quoted
                    })
                    .count();
                if n > 0 {
                    *counts.entry(n).or_default() += 1;
                }
            }
            counts
                .into_iter()
                .max_by_key(|(cells, lines)| (*lines, *cells))
                .map(|(cells, lines)| (lines, cells, mark))
        })
        .max()
        .map(|(_, _, mark)| mark)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum What {
    Date,
    Amount,
    Out,
    In,
    Who,
    About,
}

/// Beginnings of the titles that banks write, without accents nor capitals. The first that fits says it.
const TITLES: &[(What, &[&str])] = &[
    (
        What::Date,
        &[
            "date",
            "datum",
            "fecha",
            "data",
            "booking date",
            "buchungstag",
            "buchungsdatum",
            "transaction date",
            "posted",
            "posting date",
            "completed date",
            "tarih",
            "дата",
            "pvm",
            "kirjauspaiva",
            "bokforingsdag",
            "bogforingsdato",
            "dato",
        ],
    ),
    (
        What::Out,
        &[
            "debit",
            "withdrawal",
            "paid out",
            "money out",
            "soll",
            "af",
            "cargo",
            "dare",
            "ausgang",
            "belastung",
            "debito",
            "uit",
            "ut",
            "out",
        ],
    ),
    (
        What::In,
        &[
            "credit",
            "deposit",
            "paid in",
            "money in",
            "haben",
            "abono",
            "avere",
            "eingang",
            "gutschrift",
            "credito",
            "bij",
            "inn",
            "in",
        ],
    ),
    (
        What::Amount,
        &[
            "amount",
            "montant",
            "betrag",
            "importe",
            "importo",
            "bedrag",
            "valor",
            "montante",
            "quantia",
            "belopp",
            "belob",
            "belop",
            "summa",
            "maara",
            "tutar",
            "umsatz",
            "сумма",
            "сума",
            "value",
        ],
    ),
    (
        What::Who,
        &[
            "payee",
            "name",
            "nom",
            "merchant",
            "counterparty",
            "beneficia",
            "empfanger",
            "auftraggeber",
            "zahlungsempfanger",
            "beguenstigter",
            "tiers",
            "naam",
            "contrepartie",
            "ordenante",
            "destinat",
            "mottagare",
            "modtager",
            "saaja",
        ],
    ),
    (
        What::About,
        &[
            "description",
            "libelle",
            "label",
            "verwendungszweck",
            "buchungstext",
            "memo",
            "detail",
            "narrative",
            "reference",
            "concepto",
            "descri",
            "omschrijving",
            "mededeling",
            "motif",
            "communication",
            "text",
            "tekst",
            "viesti",
            "aciklama",
            "назначение",
            "призначення",
            "particulars",
        ],
    ),
];

/// Words that say which way an amount went.
const WENT_OUT: &[&str] = &[
    "af", "debit", "dbit", "d", "dr", "s", "soll", "debito", "cargo", "dare", "out",
];
const CAME_IN: &[&str] = &[
    "bij", "credit", "crdt", "c", "cr", "h", "haben", "credito", "abono", "avere", "in",
];

/// Without accents, capitals nor signs.
fn plain(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'ç' => 'c',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' | 'ı' => 'i',
            'ñ' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

impl What {
    fn of(title: &str) -> Option<What> {
        let t = plain(title);
        if t.is_empty() || t.len() > 60 {
            return None;
        }
        TITLES.iter().find_map(|(what, words)| {
            words
                .iter()
                .any(|w| {
                    // Two letters are a word of their own; more may begin one ("Libellé opération").
                    t == *w || t.starts_with(&format!("{w} ")) || (w.len() > 4 && t.starts_with(w))
                })
                .then_some(*what)
        })
    }
}

/// What the columns seem to be. `None` without a date, or without an amount.
pub fn guess(t: &Table) -> Option<Columns> {
    let some: Vec<&Vec<String>> = t.rows.iter().take(200).collect();
    let share = |i: usize, is: &dyn Fn(&str) -> bool| {
        let filled = some.iter().filter_map(|r| r.get(i)).filter(|c| !c.is_empty());
        let (mut all, mut good) = (0usize, 0usize);
        for c in filled {
            all += 1;
            good += usize::from(is(c));
        }
        all > 0 && good * 10 >= all * 8
    };
    let count = t.titles.len();
    let titled = |what: What, is: &dyn Fn(&str) -> bool| {
        (0..count).find(|i| What::of(&t.titles[*i]) == Some(what) && share(*i, is))
    };
    let is_date = |c: &str| dates_of(c).is_some();
    let is_amount =
        |c: &str| dates_of(c).is_none() && Amount::read(c, true).or_else(|| Amount::read(c, false)).is_some();
    let is_text = |c: &str| c.chars().any(char::is_alphabetic);

    let date = titled(What::Date, &is_date).or_else(|| (0..count).find(|i| share(*i, &is_date)))?;
    let out = titled(What::Out, &is_amount);
    let into = titled(What::In, &is_amount);
    let mut amount = titled(What::Amount, &is_amount);
    if amount.is_none() && (out.is_none() || into.is_none()) {
        // The one that has a decimal point somewhere, rather than a number of account.
        amount = (0..count).find(|i| {
            *i != date
                && share(*i, &is_amount)
                && some
                    .iter()
                    .filter_map(|r| r.get(*i))
                    .any(|c| c.contains([',', '.']))
        });
    }
    let both = amount.is_none();
    if both && (out.is_none() || into.is_none()) {
        return None;
    }
    let is_way = |c: &str| {
        let c = plain(c);
        WENT_OUT.contains(&c.as_str()) || CAME_IN.contains(&c.as_str())
    };
    // Only when no amount has a sign of its own.
    let way = amount
        .filter(|a| {
            !some
                .iter()
                .filter_map(|r| r.get(*a))
                .any(|c| c.contains(['-', '\u{2212}', '(']))
        })
        .and_then(|_| (0..count).find(|i| share(*i, &is_way)));
    let who = titled(What::Who, &is_text);
    let what = titled(What::About, &is_text).or_else(|| {
        (0..count).find(|i| Some(*i) != who && Some(*i) != way && *i != date && share(*i, &is_text))
    });
    Some(Columns {
        date,
        dates: order(some.iter().filter_map(|r| r.get(date)).map(String::as_str)),
        amount,
        way,
        out: out.filter(|_| both),
        into: into.filter(|_| both),
        who,
        what,
    })
}

/// Three numbers of a date, as they are written.
fn dates_of(s: &str) -> Option<[u32; 3]> {
    let first = s.split([' ', 'T']).next()?;
    if first.len() == 8 && first.bytes().all(|b| b.is_ascii_digit()) {
        let n = |r: std::ops::Range<usize>| first.get(r)?.parse().ok();
        let year: u32 = n(0..4)?;
        return (1990..=2100)
            .contains(&year)
            .then_some([year, n(4..6)?, n(6..8)?]);
    }
    let parts: Vec<&str> = first.trim_end_matches('.').split(['/', '-', '.']).collect();
    let [a, b, c] = parts[..] else { return None };
    let n = |p: &str| {
        ((1..=4).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()))
            .then(|| p.parse::<u32>().ok())
            .flatten()
    };
    let three = [n(a)?, n(b)?, n(c)?];
    let small = three.iter().filter(|n| (1..=31).contains(*n)).count();
    (small >= 2).then_some(three)
}

/// The order these dates are written in: a number over 12 is no month. When nothing says it, the day comes first, as in most of the
/// world; the person sees the dates that come out of it.
fn order<'a>(dates: impl Iterator<Item = &'a str>) -> Dates {
    let mut month_first = false;
    for [a, b, _] in dates.filter_map(dates_of) {
        if a > 31 {
            return Dates::Ymd;
        }
        if a > 12 {
            return Dates::Dmy;
        }
        month_first |= b > 12;
    }
    if month_first { Dates::Mdy } else { Dates::Dmy }
}

fn date(s: &str, order: Dates) -> Option<Date> {
    let [a, b, c] = dates_of(s)?;
    let (year, month, day) = match order {
        _ if a > 31 => (a, b, c),
        Dates::Ymd => (a, b, c),
        Dates::Dmy => (c, b, a),
        Dates::Mdy => (c, a, b),
    };
    let year = if year < 100 { 2000 + year } else { year };
    let month = Month::try_from(u8::try_from(month).ok()?).ok()?;
    Date::from_calendar_date(i32::try_from(year).ok()?, month, u8::try_from(day).ok()?).ok()
}

/// The lines of a table. Those without a date or an amount are left out: totals, notes at the end.
pub fn lines(t: &Table, c: &Columns) -> Vec<Line> {
    let cell =
        |r: &Vec<String>, i: Option<usize>| i.and_then(|i| r.get(i)).filter(|c| !c.is_empty()).cloned();
    let amounts = [c.amount, c.out, c.into];
    let comma = with_commas(
        t.rows
            .iter()
            .flat_map(|r| amounts.iter().filter_map(|i| r.get((*i)?)).map(String::as_str)),
    );
    let read = |r: &Vec<String>, i: Option<usize>| {
        cell(r, i)
            .and_then(|s| Amount::read(&s, comma))
            .filter(|a| a.as_str() != "0")
    };
    let mut lines: Vec<Line> = t
        .rows
        .iter()
        .filter_map(|r| {
            let amount = match c.amount {
                Some(_) => {
                    let amount = read(r, c.amount)?;
                    match cell(r, c.way).map(|w| plain(&w)) {
                        Some(w) if WENT_OUT.contains(&w.as_str()) => amount.out(),
                        _ => amount,
                    }
                }
                // Whatever its sign, what is in the column of what goes out went out.
                None => read(r, c.out).map(|a| a.out()).or_else(|| read(r, c.into))?,
            };
            let who = cell(r, c.who).and_then(|w| text(&w, 200));
            Some(Line {
                remote_id: String::new(),
                day: date(r.get(c.date)?, c.dates)?,
                amount,
                pending: false,
                what: cell(r, c.what).filter(|w| Some(w) != who.as_ref()),
                who,
            })
        })
        .collect();
    name_lines(&mut lines);
    lines
}

/// What an account is known by when its number is not kept: the same number gives the same name.
pub(crate) fn known_as(number: &str) -> String {
    let plain: String = number.chars().filter(char::is_ascii_alphanumeric).collect();
    let hash = Sha256::digest(format!("bragnan account {}", plain.to_ascii_uppercase()));
    hash.iter().take(16).fold(String::from("#"), |mut s, b| {
        use std::fmt::Write as _;
        let _ = write!(s, "{b:02x}");
        s
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn read(source: &str) -> (Table, Columns, Vec<Line>) {
        let t = table(source).unwrap();
        let c = guess(&t).unwrap();
        let l = lines(&t, &c);
        (t, c, l)
    }

    #[test]
    fn a_french_file_with_a_preamble_and_two_columns() {
        let (_, c, l) = read(
            "Compte;FR76 XXXX;;\nSolde au 31/05/2026;1 234,56;;\n\nDate;Libellé opération;Débit;Crédit\n\
             04/05/2026;BOULANGERIE;12,50;\n05/05/2026;SALAIRE;;1 000,00\n;Total;12,50;1 000,00\n",
        );
        assert_eq!((c.date, c.dates, c.amount), (0, Dates::Dmy, None));
        assert_eq!((c.out, c.into, c.what), (Some(2), Some(3), Some(1)));
        assert_eq!(l.len(), 2, "the total is no line");
        assert_eq!((l[0].amount.as_str(), l[1].amount.as_str()), ("-12.5", "1000"));
        assert_eq!(l[0].day.to_string(), "2026-05-04");
    }

    #[test]
    fn an_american_and_a_german_file() {
        let (_, c, l) = read(
            "Transaction Date,Posted,Description,Amount\n05/14/2026,05/15/2026,\"Coffee, large\",-4.50\n\
             05/02/2026,05/03/2026,Refund,\"1,200.00\"\n",
        );
        assert_eq!((c.dates, c.amount, c.what), (Dates::Mdy, Some(3), Some(2)));
        assert_eq!(l[0].day.to_string(), "2026-05-14");
        assert_eq!(l[0].what.as_deref(), Some("Coffee, large"));
        assert_eq!(l[1].amount.as_str(), "1200");
        let (_, c, l) =
            read("Buchungstag;Empfänger;Verwendungszweck;Betrag (EUR)\n04.05.26;Bäcker;Brot;-1.234,56\n");
        assert_eq!((c.dates, c.who, c.what), (Dates::Dmy, Some(1), Some(2)));
        assert_eq!(
            (l[0].amount.as_str(), l[0].day.to_string().as_str()),
            ("-1234.56", "2026-05-04")
        );
        assert_eq!(l[0].who.as_deref(), Some("Bäcker"));
    }

    #[test]
    fn a_word_beside_the_amount_says_which_way_it_went() {
        let (_, c, l) = read(
            "\"Datum\";\"Naam / Omschrijving\";\"Af Bij\";\"Bedrag (EUR)\"\n\
             \"20260504\";\"Bakker\";\"Af\";\"3,20\"\n\"20260505\";\"Werkgever\";\"Bij\";\"1000,00\"\n",
        );
        assert_eq!((c.way, c.amount, c.who), (Some(2), Some(3), Some(1)));
        assert_eq!((l[0].amount.as_str(), l[1].amount.as_str()), ("-3.2", "1000"));
    }

    #[test]
    fn a_file_without_titles_and_one_that_is_no_table() {
        let (t, c, l) = read("2026-05-04\tBakery\t-3.20\n2026-05-05\tBook\t-9.00\n");
        assert_eq!(t.titles, ["", "", ""]);
        assert_eq!(
            (c.date, c.dates, c.amount, c.what),
            (0, Dates::Ymd, Some(2), Some(1))
        );
        assert_eq!(l.len(), 2);
        assert!(table("Dear all,\nsee you on Monday").is_none());
        assert!(table("").is_none());
    }

    #[test]
    fn the_person_corrects_what_was_guessed() {
        let t = table("Date,Description,Amount\n03/04/2026,Tea,-1.00\n").unwrap();
        let mut c = guess(&t).unwrap();
        assert_eq!(lines(&t, &c)[0].day.to_string(), "2026-04-03");
        c.dates = Dates::Mdy;
        assert_eq!(lines(&t, &c)[0].day.to_string(), "2026-03-04");
        // A column that is not there.
        c.amount = Some(40);
        assert!(lines(&t, &c).is_empty());
        assert_eq!(known_as("DE89 3704"), known_as("de893704"));
    }
}

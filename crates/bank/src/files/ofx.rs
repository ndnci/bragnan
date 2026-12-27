// cspell:ignore ACCTID ACCTTYPE AVAILBAL BALAMT BANKACCTFROM BANKID BANKMSGSRSV BANKTRANLIST CCACCTFROM
// cspell:ignore CCSTMTRS CURDEF DTASOF DTPOSTED FITID LEDGERBAL OFXHEADER OFXSGML STMTRS STMTTRN STMTTRNRS
// cspell:ignore TRNAMT TRNTYPE
//! OFX, which QuickBooks and Quicken files are too: tags that old versions never close.

use time::{Date, Month};

use crate::{Amount, Line, MAX_ACCOUNTS, MAX_LINES, SeenAccount, currency, ending, name_lines, text};

pub fn read(source: &str) -> Vec<SeenAccount> {
    let mut all: Vec<SeenAccount> = Vec::new();
    let mut now: Option<Open> = None;
    let mut line: Option<Raw> = None;
    let mut in_ledger = false;
    // Everything before the first tag is a header.
    for part in source.split('<').skip(1) {
        let Some((tag, value)) = part.split_once('>') else {
            continue;
        };
        let tag = tag.trim().to_ascii_uppercase();
        let value = unescape(value.trim());
        match tag.as_str() {
            "STMTRS" | "CCSTMTRS" => {
                keep(&mut all, now.take());
                now = Some(Open::default());
            }
            "/STMTRS" | "/CCSTMTRS" => keep(&mut all, now.take()),
            "STMTTRN" => line = Some(Raw::default()),
            // A file without closing tags ends a line with the next one, or with the list.
            "/STMTTRN" | "/BANKTRANLIST" | "LEDGERBAL" => {
                if let (Some(open), Some(raw)) = (&mut now, line.take()) {
                    open.lines.extend(raw.line());
                }
                in_ledger = tag == "LEDGERBAL";
            }
            "/LEDGERBAL" | "AVAILBAL" => in_ledger = false,
            _ if value.is_empty() => {}
            _ => {
                if let Some(raw) = &mut line {
                    raw.set(&tag, value);
                } else if let Some(open) = &mut now {
                    match tag.as_str() {
                        "CURDEF" => open.currency = currency(&value),
                        "ACCTID" if open.number.is_none() => open.number = Some(value),
                        "ACCTTYPE" => open.kind = Some(value),
                        "BALAMT" if in_ledger => open.balance = number(&value),
                        "DTASOF" if in_ledger => open.balance_on = date(&value),
                        _ => {}
                    }
                }
            }
        }
    }
    keep(&mut all, now);
    all.truncate(MAX_ACCOUNTS);
    all
}

#[derive(Default)]
struct Open {
    number: Option<String>,
    kind: Option<String>,
    currency: Option<String>,
    balance: Option<Amount>,
    balance_on: Option<Date>,
    lines: Vec<Line>,
}

#[derive(Default)]
struct Raw {
    id: Option<String>,
    day: Option<Date>,
    amount: Option<Amount>,
    name: Option<String>,
    memo: Option<String>,
}

impl Raw {
    fn set(&mut self, tag: &str, value: String) {
        match tag {
            "FITID" => self.id = text(&value, 300),
            "DTPOSTED" => self.day = date(&value),
            "TRNAMT" => self.amount = number(&value),
            "NAME" | "PAYEE" => self.name = text(&value, 200),
            "MEMO" => self.memo = text(&value, 500),
            _ => {}
        }
    }

    fn line(self) -> Option<Line> {
        Some(Line {
            remote_id: self.id.unwrap_or_default(),
            day: self.day?,
            amount: self.amount?,
            pending: false,
            what: self.memo.filter(|m| self.name.as_ref() != Some(m)),
            who: self.name,
        })
    }
}

fn keep(all: &mut Vec<SeenAccount>, open: Option<Open>) {
    let Some(mut o) = open else { return };
    let Some(currency) = o.currency else { return };
    let number = o.number.unwrap_or_default();
    if number.is_empty() && o.lines.is_empty() {
        return;
    }
    o.lines.truncate(MAX_LINES);
    name_lines(&mut o.lines);
    let ending = ending(&number);
    all.push(SeenAccount {
        remote_id: super::table::known_as(&number),
        handle: None,
        bank: None,
        name: o
            .kind
            .as_deref()
            .and_then(|k| text(k, 120))
            .unwrap_or_else(|| currency.clone()),
        ending,
        currency,
        balance: o.balance,
        balance_on: o.balance_on,
        lines: o.lines,
    });
}

/// `-12.50`, and `-12,50` where some banks write it so.
fn number(s: &str) -> Option<Amount> {
    Amount::parse(s).or_else(|| Amount::read(s, s.contains(',') && !s.contains('.')))
}

/// `20260504`, with or without an hour and a time zone after it.
fn date(s: &str) -> Option<Date> {
    let year: i32 = s.get(..4)?.parse().ok()?;
    let month: u8 = s.get(4..6)?.parse().ok()?;
    let day: u8 = s.get(6..8)?.parse().ok()?;
    Date::from_calendar_date(year, Month::try_from(month).ok()?, day).ok()
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const OLD: &str = "OFXHEADER:100\nDATA:OFXSGML\n\n<OFX><BANKMSGSRSV1><STMTTRNRS><STMTRS>\n<CURDEF>EUR\n\
        <BANKACCTFROM><BANKID>30002<ACCTID>00001234567<ACCTTYPE>CHECKING</BANKACCTFROM>\n<BANKTRANLIST><DTSTART>20260501\n\
        <STMTTRN><TRNTYPE>DEBIT<DTPOSTED>20260504120000[+1:CET]<TRNAMT>-12,50<FITID>A1<NAME>BAKERY &amp; CO<MEMO>Bread</STMTTRN>\n\
        <STMTTRN><TRNTYPE>CREDIT<DTPOSTED>20260505<TRNAMT>+1000.00<FITID>A2<NAME>Salary<MEMO>Salary\n</STMTTRN>\n\
        </BANKTRANLIST><LEDGERBAL><BALAMT>2000.10<DTASOF>20260531</LEDGERBAL><AVAILBAL><BALAMT>1.00<DTASOF>20260531</AVAILBAL>\n\
        </STMTRS></STMTTRNRS></BANKMSGSRSV1></OFX>";

    #[test]
    fn a_file_without_closing_tags_is_read() {
        let all = read(OLD);
        assert_eq!(all.len(), 1);
        let a = &all[0];
        assert_eq!((a.currency.as_str(), a.ending.as_deref()), ("EUR", Some("4567")));
        assert!(!a.remote_id.contains("1234567"), "the number is not kept");
        assert_eq!(a.balance.as_ref().unwrap().as_str(), "2000.1");
        assert_eq!(a.lines.len(), 2);
        assert_eq!(a.lines[0].amount.as_str(), "-12.5");
        assert_eq!(a.lines[0].who.as_deref(), Some("BAKERY & CO"));
        assert_eq!(a.lines[0].day.to_string(), "2026-05-04");
        assert_eq!(a.lines[1].what, None);
    }

    #[test]
    fn a_file_with_closing_tags_is_read_and_nonsense_is_not() {
        let xml = "<?xml version=\"1.0\"?><OFX><CCSTMTRS><CURDEF>USD</CURDEF><CCACCTFROM><ACCTID>4111</ACCTID></CCACCTFROM>\
            <BANKTRANLIST><STMTTRN><DTPOSTED>20260101</DTPOSTED><TRNAMT>-1</TRNAMT><FITID>1</FITID></STMTTRN>\
            <STMTTRN><DTPOSTED>bad</DTPOSTED><TRNAMT>-1</TRNAMT></STMTTRN></BANKTRANLIST></CCSTMTRS></OFX>";
        let all = read(xml);
        assert_eq!(all[0].lines.len(), 1);
        assert!(read("<OFX><STMTRS><CURDEF>").is_empty());
        assert!(read("").is_empty());
    }
}

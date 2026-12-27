// cspell:ignore Addtl Bookg CLBD CRDT Cdtr Cstmr DBIT Dbtr ITBD Instn Ntfctn Ntry OPBD Othr PDNG Prtry Pties
// cspell:ignore Rltd Svcr Ustrd
//! CAMT.052, .053 and .054 (ISO 20022): the XML statements of European banks.

use roxmltree::{Document, Node, ParsingOptions};
use time::Date;
use time::format_description::well_known::Iso8601;

use crate::{
    Amount, Failure, Line, MAX_ACCOUNTS, MAX_LINES, SeenAccount, currency, ending, name_lines, text,
};

type El<'a> = Node<'a, 'a>;

pub fn read(source: &str) -> Result<Vec<SeenAccount>, Failure> {
    let options = ParsingOptions {
        allow_dtd: false,
        nodes_limit: 3_000_000,
        ..ParsingOptions::default()
    };
    let doc = Document::parse_with_options(source, options).map_err(|_| Failure::Protocol)?;
    let mut all: Vec<SeenAccount> = Vec::new();
    for s in doc
        .descendants()
        .filter(|n| matches!(n.tag_name().name(), "Stmt" | "Rpt" | "Ntfctn"))
    {
        let Some(read) = statement(s) else { continue };
        // A file has one statement for each day: they are the same account.
        match all.iter().position(|a| a.remote_id == read.remote_id) {
            Some(i) => {
                let a = &mut all[i];
                a.lines.extend(read.lines);
                if read.balance_on >= a.balance_on && read.balance.is_some() {
                    (a.balance, a.balance_on) = (read.balance, read.balance_on);
                }
            }
            None if all.len() < MAX_ACCOUNTS => all.push(read),
            None => {}
        }
    }
    for a in &mut all {
        a.lines.truncate(MAX_LINES);
        name_lines(&mut a.lines);
    }
    Ok(all)
}

/// The first element at this path.
fn at<'a>(n: El<'a>, path: &[&str]) -> Option<El<'a>> {
    path.iter()
        .try_fold(n, |n, name| n.children().find(|c| c.tag_name().name() == *name))
}

fn said<'a>(n: El<'a>, path: &[&str]) -> Option<&'a str> {
    at(n, path)?.text().map(str::trim).filter(|t| !t.is_empty())
}

fn day(n: El<'_>, path: &[&str]) -> Option<Date> {
    let d = at(n, path)?;
    let s = said(d, &["Dt"]).or_else(|| said(d, &["DtTm"]))?;
    Date::parse(s.get(..10)?, &Iso8601::DATE).ok()
}

/// With its sign: an amount is written without one, and beside it which way it goes.
fn signed(n: El<'_>) -> Option<Amount> {
    let amount = Amount::parse(said(n, &["Amt"])?)?;
    Some(if said(n, &["CdtDbtInd"])? == "DBIT" {
        amount.out()
    } else {
        amount
    })
}

fn statement(s: El<'_>) -> Option<SeenAccount> {
    let acct = at(s, &["Acct"])?;
    let number = said(acct, &["Id", "IBAN"]).or_else(|| said(acct, &["Id", "Othr", "Id"]))?;
    let entries: Vec<El<'_>> = s.children().filter(|c| c.tag_name().name() == "Ntry").collect();
    let money = said(acct, &["Ccy"])
        .or_else(|| {
            s.descendants()
                .find(|n| n.tag_name().name() == "Amt")
                .and_then(|a| a.attribute("Ccy"))
        })
        .and_then(currency)?;
    let mut balance = None;
    for b in s.children().filter(|c| c.tag_name().name() == "Bal") {
        let kind = said(b, &["Tp", "CdOrPrtry", "Cd"]).unwrap_or_default();
        // What was booked at the end, or what is there in the meantime.
        if matches!(kind, "CLBD" | "ITBD") && (balance.is_none() || kind == "CLBD") {
            balance = signed(b).map(|a| (a, day(b, &["Dt"])));
        }
    }
    let (balance, balance_on) = balance.map_or((None, None), |(a, d)| (Some(a), d));
    Some(SeenAccount {
        remote_id: super::table::known_as(number),
        handle: None,
        bank: said(acct, &["Svcr", "FinInstnId", "Nm"]).and_then(|b| text(b, 120)),
        name: said(acct, &["Nm"])
            .or_else(|| said(acct, &["Tp", "Prtry"]))
            .and_then(|n| text(n, 120))
            .unwrap_or_else(|| money.clone()),
        ending: ending(number),
        currency: money,
        balance,
        balance_on,
        lines: entries.into_iter().filter_map(entry).collect(),
    })
}

fn entry(n: El<'_>) -> Option<Line> {
    let status = said(n, &["Sts", "Cd"]).or_else(|| said(n, &["Sts"]));
    let amount = signed(n)?;
    let details = at(n, &["NtryDtls", "TxDtls"]);
    let other = if amount.as_str().starts_with('-') {
        "Cdtr"
    } else {
        "Dbtr"
    };
    let who = details.and_then(|d| {
        said(d, &["RltdPties", other, "Nm"]).or_else(|| said(d, &["RltdPties", other, "Pty", "Nm"]))
    });
    let words = details.and_then(|d| at(d, &["RmtInf"])).map(|r| {
        r.children()
            .filter(|c| c.tag_name().name() == "Ustrd")
            .filter_map(|c| c.text())
            .collect::<Vec<_>>()
            .join(" ")
    });
    Some(Line {
        remote_id: said(n, &["AcctSvcrRef"])
            .and_then(|r| text(r, 300))
            .unwrap_or_default(),
        day: day(n, &["BookgDt"]).or_else(|| day(n, &["ValDt"]))?,
        pending: status == Some("PDNG"),
        who: who.and_then(|w| text(w, 200)),
        what: words
            .filter(|w| !w.trim().is_empty())
            .as_deref()
            .or_else(|| said(n, &["AddtlNtryInf"]))
            .and_then(|w| text(w, 500)),
        amount,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn stmt(day: &str, balance: &str, entries: &str) -> String {
        format!(
            "<Stmt><Acct><Id><IBAN>DE89370400440532013000</IBAN></Id><Ccy>EUR</Ccy><Svcr><FinInstnId><Nm>Harbour Bank</Nm></FinInstnId></Svcr></Acct>
             <Bal><Tp><CdOrPrtry><Cd>OPBD</Cd></CdOrPrtry></Tp><Amt Ccy=\"EUR\">1</Amt><CdtDbtInd>CRDT</CdtDbtInd><Dt><Dt>{day}</Dt></Dt></Bal>
             <Bal><Tp><CdOrPrtry><Cd>CLBD</Cd></CdOrPrtry></Tp><Amt Ccy=\"EUR\">{balance}</Amt><CdtDbtInd>CRDT</CdtDbtInd><Dt><Dt>{day}</Dt></Dt></Bal>
             {entries}</Stmt>"
        )
    }

    #[test]
    fn the_statements_of_several_days_are_one_account() {
        let one = "<Ntry><Amt Ccy=\"EUR\">12.50</Amt><CdtDbtInd>DBIT</CdtDbtInd><Sts>BOOK</Sts><BookgDt><Dt>2026-05-04</Dt></BookgDt>
            <AcctSvcrRef>R1</AcctSvcrRef><NtryDtls><TxDtls><RltdPties><Cdtr><Nm>Bakery</Nm></Cdtr></RltdPties>
            <RmtInf><Ustrd>Bread</Ustrd><Ustrd>and milk</Ustrd></RmtInf></TxDtls></NtryDtls></Ntry>";
        let two = "<Ntry><Amt Ccy=\"EUR\">1000</Amt><CdtDbtInd>CRDT</CdtDbtInd><Sts><Cd>PDNG</Cd></Sts><ValDt><DtTm>2026-05-05T08:00:00</DtTm></ValDt>
            <NtryDtls><TxDtls><RltdPties><Dbtr><Pty><Nm>Employer</Nm></Pty></Dbtr></RltdPties></TxDtls></NtryDtls>
            <AddtlNtryInf>Salary</AddtlNtryInf></Ntry>";
        let xml = format!(
            "<?xml version=\"1.0\"?><Document xmlns=\"urn:iso:std:iso:20022:tech:xsd:camt.053.001.08\"><BkToCstmrStmt>{}{}</BkToCstmrStmt></Document>",
            stmt("2026-05-04", "100.10", one),
            stmt("2026-05-05", "1100.10", two)
        );
        let all = read(&xml).unwrap();
        assert_eq!(all.len(), 1);
        let a = &all[0];
        assert_eq!(a.bank.as_deref(), Some("Harbour Bank"));
        assert_eq!(a.ending.as_deref(), Some("3000"));
        assert!(!a.remote_id.contains("3704"));
        assert_eq!(a.balance.as_ref().unwrap().as_str(), "1100.1");
        assert_eq!(a.lines[0].amount.as_str(), "-12.5");
        assert_eq!(a.lines[0].what.as_deref(), Some("Bread and milk"));
        assert_eq!(a.lines[1].who.as_deref(), Some("Employer"));
        assert!(a.lines[1].pending);
        assert!(a.lines[1].remote_id.starts_with('~'));
    }

    #[test]
    fn a_file_that_names_others_is_refused() {
        let xml = "<!DOCTYPE x [<!ENTITY a SYSTEM \"file:///etc/passwd\">]><Document>&a;</Document>";
        assert_eq!(read(xml), Err(Failure::Protocol));
        assert_eq!(read("<Document/>"), Ok(vec![]));
    }
}

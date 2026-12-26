//! vCard 2.1, 3.0 (RFC 2426) and 4.0 (RFC 6350), read only: what a phone exports and what a CardDAV server keeps.
//! Photos, notes and everything Bragnan has no use for are left where they are.

use super::{Birthday, Contact, MAX_CONTACTS, Way};
use crate::ical::{self, Prop};

/// A file larger than this is refused.
pub const MAX_BYTES: usize = 20 * 1024 * 1024;

/// One line of a card, whatever the version: the group (`item1.`) goes, and the bare words of 2.1
/// (`TEL;CELL:`) become types.
fn property(line: &str) -> Option<Prop> {
    let head = line.split(':').next()?;
    let name = head.split(';').next()?;
    let line = match name.rfind('.') {
        Some(dot) => &line[dot + 1..],
        None => line,
    };
    let mut p = ical::content_line(line)?;
    let head = line.split(':').next()?;
    for word in head.split(';').skip(1).filter(|w| !w.contains('=')) {
        let word = word.trim().to_ascii_uppercase();
        let key = if matches!(word.as_str(), "QUOTED-PRINTABLE" | "BASE64") {
            "ENCODING"
        } else {
            "TYPE"
        };
        p.params.push((key.into(), word));
    }
    Some(p)
}

/// The lines of a file, folded ones and the soft breaks of quoted-printable ones put back together.
fn lines(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut soft = false;
    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if soft && let Some(last) = out.last_mut() {
            last.push_str(line.strip_suffix('=').unwrap_or(line));
            soft = line.ends_with('=');
            continue;
        }
        if let Some(rest) = line.strip_prefix([' ', '\t'])
            && let Some(last) = out.last_mut()
        {
            last.push_str(rest);
            continue;
        }
        let head = line.split(':').next().unwrap_or_default().to_ascii_uppercase();
        soft = head.contains("QUOTED-PRINTABLE") && line.ends_with('=');
        if !line.is_empty() {
            out.push(line.strip_suffix('=').filter(|_| soft).unwrap_or(line).to_owned());
        }
    }
    out
}

fn quoted_printable(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
        if b[i] == b'='
            && let (Some(h), Some(l)) = (
                b.get(i + 1).copied().and_then(hex),
                b.get(i + 2).copied().and_then(hex),
            )
        {
            out.push(h * 16 + l);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn raw_value(p: &Prop) -> String {
    let coded = p
        .param("ENCODING")
        .is_some_and(|e| e.eq_ignore_ascii_case("QUOTED-PRINTABLE"));
    if coded {
        quoted_printable(&p.value)
    } else {
        p.value.clone()
    }
}

fn value(p: &Prop) -> String {
    ical::unescape(&raw_value(p))
}

/// The parts of a structured value (`N`, `ADR`, `ORG`), separated by `;`.
fn parts(p: &Prop) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut chars = raw_value(p).chars().collect::<Vec<_>>().into_iter();
    while let Some(c) = chars.next() {
        match (c, out.last_mut()) {
            ('\\', Some(last)) => match chars.next() {
                Some('n' | 'N') => last.push(' '),
                Some(o) => last.push(o),
                None => {}
            },
            (';', _) => out.push(String::new()),
            (c, Some(last)) => last.push(c),
            (_, None) => {}
        }
    }
    out.iter().map(|s| s.trim().to_owned()).collect()
}

/// What an address or a number is for, among what every version and service writes.
fn label(p: &Prop) -> Option<String> {
    let types: Vec<String> = p
        .params
        .iter()
        .filter(|(k, _)| k == "TYPE")
        .flat_map(|(_, v)| v.split(','))
        .map(|t| t.trim().to_ascii_uppercase())
        .collect();
    [
        ("CELL", "mobile"),
        ("IPHONE", "mobile"),
        ("WORK", "work"),
        ("HOME", "home"),
    ]
    .iter()
    .find(|(t, _)| types.iter().any(|x| x == t))
    .map(|(_, l)| (*l).to_owned())
}

/// `1985-04-12`, `19850412`, `--0412`, `--04-12`, with or without a time after it.
fn birthday(p: &Prop) -> Option<Birthday> {
    let v = p.value.trim();
    let day = v.split('T').next()?;
    let (year, rest) = match day.strip_prefix("--") {
        Some(rest) => (None, rest),
        None => (Some(day.get(..4)?.parse::<i16>().ok()?), day.get(4..)?),
    };
    let digits: String = rest.chars().filter(char::is_ascii_digit).collect();
    let (m, d) = (digits.get(..2)?.parse().ok()?, digits.get(2..4)?.parse().ok()?);
    // Apple writes a year that is not one, and says so.
    let year = year.filter(|y| {
        p.param("X-APPLE-OMIT-YEAR")
            .is_none_or(|o| o.trim() != y.to_string())
    });
    Birthday::new(d, m, year)
}

fn contact(props: &[Prop]) -> Option<Contact> {
    let first = |name: &str| props.iter().find(|p| p.name == name);
    // A list of people is not one of them.
    if ["KIND", "X-ADDRESSBOOKSERVER-KIND"]
        .iter()
        .any(|k| first(k).is_some_and(|p| p.value.trim().eq_ignore_ascii_case("group")))
    {
        return None;
    }
    let some = |s: String| (!s.trim().is_empty()).then_some(s);
    let n = first("N").map(parts).unwrap_or_default();
    let ways = |name: &str| -> Vec<Way> {
        props
            .iter()
            .filter(|p| p.name == name)
            .map(|p| {
                let v = value(p);
                Way {
                    // 4.0 may write them as addresses of the web.
                    value: v
                        .strip_prefix("tel:")
                        .or_else(|| v.strip_prefix("mailto:"))
                        .unwrap_or(&v)
                        .to_owned(),
                    label: label(p),
                }
            })
            .collect()
    };
    let address = first("ADR").map(|p| {
        parts(p)
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", ")
    });
    Some(Contact {
        remote_id: first("UID").map(value).unwrap_or_default().trim().to_owned(),
        etag: None,
        name: first("FN").map(value).unwrap_or_default(),
        first_name: n.get(1).cloned().and_then(some),
        last_name: n.first().cloned().and_then(some),
        nickname: first("NICKNAME").map(value).and_then(some),
        organization: first("ORG")
            .map(|p| {
                parts(p)
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .and_then(some),
        job: first("TITLE").map(value).and_then(some),
        emails: ways("EMAIL"),
        phones: ways("TEL"),
        birthday: first("BDAY").and_then(birthday),
        address: address.and_then(some),
    })
}

/// The contacts of a file or of an answer. Those without an identifier are named by their place in it.
pub fn read(text: &str) -> Vec<Contact> {
    let mut out = Vec::new();
    let mut card: Option<Vec<Prop>> = None;
    for line in lines(text) {
        let Some(p) = property(&line) else { continue };
        let is_card = p.value.trim().eq_ignore_ascii_case("VCARD");
        match p.name.as_str() {
            "BEGIN" if is_card => card = Some(Vec::new()),
            "END" if is_card => {
                let Some(mut c) = card.take().and_then(|props| contact(&props)) else {
                    continue;
                };
                if c.remote_id.is_empty() {
                    c.remote_id = format!("#{}", out.len());
                }
                out.extend(c.clean());
                if out.len() == MAX_CONTACTS {
                    break;
                }
            }
            _ => {
                if let Some(props) = &mut card {
                    props.push(p);
                }
            }
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn what_icloud_keeps() {
        let c = &read(
            "BEGIN:VCARD\r\nVERSION:3.0\r\nN:Moreau;Zoé;;;\r\nFN:Zoé Moreau\r\nORG:Harbour\\, Ltd;Sales;\r\n\
             EMAIL;type=INTERNET;type=HOME;type=pref:zoe@example.test\r\nitem1.TEL;type=pref:+33 6 12 34 56 78\r\n\
             item1.X-ABLabel:_$!<Mobile>!$_\r\nTEL;type=CELL;type=VOICE:0612345679\r\n\
             BDAY;X-APPLE-OMIT-YEAR=1604;value=date:1604-04-12\r\nADR;type=HOME:;;1 rue du\r\n  Port;Marseille;;13002;France\r\n\
             PHOTO;ENCODING=b;TYPE=JPEG:AAAA\r\nUID:abc-1\r\nEND:VCARD\r\n",
        )[0];
        assert_eq!((c.remote_id.as_str(), c.name.as_str()), ("abc-1", "Zoé Moreau"));
        assert_eq!(
            (c.first_name.as_deref(), c.last_name.as_deref()),
            (Some("Zoé"), Some("Moreau"))
        );
        assert_eq!(c.organization.as_deref(), Some("Harbour, Ltd, Sales"));
        assert_eq!(c.emails[0].label.as_deref(), Some("home"));
        assert_eq!(c.phones.len(), 2);
        assert_eq!(c.phones[1].label.as_deref(), Some("mobile"));
        assert_eq!(c.birthday, Birthday::new(12, 4, None));
        assert_eq!(
            c.address.as_deref(),
            Some("1 rue du Port, Marseille, 13002, France")
        );
    }

    #[test]
    fn what_an_old_phone_exports() {
        let c = &read(
            "BEGIN:VCARD\nVERSION:2.1\nN;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:Moreau;Zo=C3=A9;;;\n\
             FN;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:Zo=C3=A9 =\nMoreau\nTEL;CELL:0612345678\nEND:VCARD\n",
        )[0];
        assert_eq!(c.name, "Zoé Moreau");
        assert_eq!(c.first_name.as_deref(), Some("Zoé"));
        assert_eq!(c.phones[0].label.as_deref(), Some("mobile"));
        assert_eq!(c.remote_id, "#0");
    }

    #[test]
    fn version_four_lists_and_what_is_not_a_card() {
        let all = read(
            "BEGIN:VCARD\nVERSION:4.0\nKIND:group\nFN:Friends\nUID:g\nEND:VCARD\n\
             BEGIN:VCARD\nVERSION:4.0\nFN:Ada\nTEL;VALUE=uri;TYPE=\"voice,work\":tel:+33-1-23-45-67-89\n\
             EMAIL:mailto:ada@example.test\nBDAY:19851210T000000Z\nUID:a\nEND:VCARD\n\
             BEGIN:VCARD\nVERSION:4.0\nEND:VCARD\nBEGIN:VCARD\nFN:Never closed",
        );
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].phones[0].value, "+33-1-23-45-67-89");
        assert_eq!(all[0].phones[0].label.as_deref(), Some("work"));
        assert_eq!(all[0].emails[0].value, "ada@example.test");
        assert_eq!(all[0].birthday, Birthday::new(10, 12, Some(1985)));
        assert!(read("hello").is_empty());
        for bad in ["BDAY:", "BDAY:é12345", "BDAY:--1", "N", "TEL;:"] {
            read(&format!("BEGIN:VCARD\nFN:A\n{bad}\nEND:VCARD"));
        }
    }
}

//! The names of folders as people write them. IMAP writes what is not ASCII in a base64 of its own (RFC 3501,
//! 5.1.3): "Envoy&AOk-s" is "Envoyés".

// Names of folders in other languages, on purpose. cspell:ignore Envoy Envoyés

use base64::Engine;
use base64::alphabet::IMAP_MUTF7;
use base64::engine::general_purpose::{GeneralPurpose, NO_PAD};

const MUTF7: GeneralPurpose = GeneralPurpose::new(&IMAP_MUTF7, NO_PAD);

/// The name a person reads. What is not written as it should be stays as it is.
pub fn shown(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut rest = name;
    while let Some((before, after)) = rest.split_once('&') {
        out.push_str(before);
        let Some((coded, left)) = after.split_once('-') else {
            return name.to_owned();
        };
        if coded.is_empty() {
            out.push('&');
        } else {
            let Some(word) = decoded(coded) else {
                return name.to_owned();
            };
            out.push_str(&word);
        }
        rest = left;
    }
    out.push_str(rest);
    out
}

fn decoded(coded: &str) -> Option<String> {
    let bytes = MUTF7.decode(coded).ok()?;
    let units: Vec<u16> = bytes
        .chunks(2)
        .map(|pair| <[u8; 2]>::try_from(pair).map(u16::from_be_bytes))
        .collect::<Result<_, _>>()
        .ok()?;
    let word = String::from_utf16(&units).ok()?;
    (!word.chars().any(char::is_control)).then_some(word)
}

/// The name as the server wants it.
pub fn written(name: &str) -> String {
    fn flush(waiting: &mut Vec<u8>, out: &mut String) {
        if !waiting.is_empty() {
            out.push('&');
            out.push_str(&MUTF7.encode(&*waiting));
            out.push('-');
            waiting.clear();
        }
    }
    let mut out = String::with_capacity(name.len());
    let mut waiting = Vec::new();
    for c in name.chars() {
        if matches!(c, ' '..='~') {
            flush(&mut waiting, &mut out);
            out.push(c);
            if c == '&' {
                out.push('-');
            }
        } else {
            for unit in c.encode_utf16(&mut [0; 2]) {
                waiting.extend_from_slice(&unit.to_be_bytes());
            }
        }
    }
    flush(&mut waiting, &mut out);
    out
}

/// The folder of the server that `asked` names, as the server writes it or as people do.
pub fn find<'a>(all: &'a [String], asked: &str) -> Option<&'a String> {
    all.iter().find(|n| *n == asked).or_else(|| {
        let asked = asked.to_lowercase();
        all.iter().find(|n| shown(n).to_lowercase() == asked)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_read_and_written_as_the_server_does() {
        for (server, person) in [
            ("INBOX", "INBOX"),
            ("Envoy&AOk-s", "Envoyés"),
            ("R&-D", "R&D"),
            ("&U,BTFw-/2027", "台北/2027"),
            ("&2DzfDA-", "🌌"),
        ] {
            assert_eq!(shown(server), person);
            assert_eq!(written(person), server);
        }
        // Not written as it should be: shown as it came.
        for odd in ["a & b", "&AO-x", "&!!-"] {
            assert_eq!(shown(odd), odd);
        }
    }

    #[test]
    fn a_folder_is_found_by_either_name() {
        let all = ["INBOX".to_owned(), "Envoy&AOk-s".to_owned()];
        assert_eq!(find(&all, "envoyés"), all.get(1));
        assert_eq!(find(&all, "Envoy&AOk-s"), all.get(1));
        assert_eq!(find(&all, "inbox"), all.first());
        assert_eq!(find(&all, "Bills"), None);
    }
}

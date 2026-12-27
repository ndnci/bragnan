// cspell:ignore Montant OFXHEADER
//! A statement that the person saved from the site of their bank. What a file says is untrusted and bounded.

pub mod camt;
pub mod ofx;
pub mod table;

use serde::Serialize;

use crate::{Failure, SeenAccount};

pub const MAX_BYTES: usize = 15 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
#[schema(as = StatementFormat)]
pub enum Format {
    /// Lines and columns (`.csv`): the person says what each column is.
    Table,
    /// `.ofx`, `.qfx`, `.qbo`.
    Ofx,
    /// The XML of European banks (CAMT.052, .053 or .054).
    Camt,
}

/// The text of a file, whatever wrote it: UTF-8, UTF-16 with its mark, or Latin 1.
pub fn decode(bytes: &[u8]) -> String {
    match bytes {
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        [0xFF, 0xFE, rest @ ..] => wide(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => wide(rest, u16::from_be_bytes),
        _ => match std::str::from_utf8(bytes) {
            Ok(s) => s.to_owned(),
            Err(_) => bytes.iter().map(|b| latin(*b)).collect(),
        },
    }
}

fn wide(bytes: &[u8], read: fn([u8; 2]) -> u16) -> String {
    let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|p| read(*p)).collect();
    String::from_utf16_lossy(&units)
}

/// Windows writes a few signs where Latin 1 has none.
fn latin(b: u8) -> char {
    match b {
        0x80 => '€',
        0x8A => 'Š',
        0x8E => 'Ž',
        0x91 | 0x92 => '’',
        0x93 | 0x94 => '"',
        0x96 | 0x97 => '-',
        0x9A => 'š',
        0x9E => 'ž',
        _ => char::from(b),
    }
}

pub fn format(text: &str) -> Format {
    let start: String = text.chars().take(4000).collect::<String>().to_ascii_uppercase();
    if start.contains("<OFX>") || start.contains("OFXHEADER") {
        Format::Ofx
    } else if start.trim_start().starts_with("<") && start.contains("CAMT.05") {
        Format::Camt
    } else {
        Format::Table
    }
}

/// The accounts of a statement that says by itself what each thing is.
pub fn read(format: Format, text: &str) -> Result<Vec<SeenAccount>, Failure> {
    let accounts = match format {
        Format::Ofx => ofx::read(text),
        Format::Camt => camt::read(text)?,
        Format::Table => return Err(Failure::Protocol),
    };
    if accounts.is_empty() {
        return Err(Failure::NoAccounts);
    }
    Ok(accounts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_read_in_the_writing_of_its_bank() {
        assert_eq!(decode("Café €".as_bytes()), "Café €");
        assert_eq!(decode(b"Caf\xe9 \x80"), "Café €");
        assert_eq!(decode(b"\xef\xbb\xbfDate"), "Date");
        assert_eq!(decode(b"\xff\xfeD\0a\0"), "Da");
        assert_eq!(format("OFXHEADER:100\n<OFX>"), Format::Ofx);
        assert_eq!(
            format(
                "<?xml version=\"1.0\"?><Document xmlns=\"urn:iso:std:iso:20022:tech:xsd:camt.053.001.02\">"
            ),
            Format::Camt
        );
        assert_eq!(format("Date;Montant\n"), Format::Table);
    }
}

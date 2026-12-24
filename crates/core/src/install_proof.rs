//! The proof that goes with the count of installations (ADR-0125): a small calculation, different for each
//! number and each week. It costs an installation a few seconds a week, and somebody who invents
//! installations as much for each of them, each week. It proves nothing about who sends it.

use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use uuid::Uuid;

/// The first bits of the digest that are zero: about four million tries.
pub const BITS: u32 = 22;

/// The week a message is sent in, as ISO 8601 writes it: `2026-W52`.
pub fn week(at: OffsetDateTime) -> String {
    let (year, week, _) = at.to_offset(time::UtcOffset::UTC).to_iso_week_date();
    format!("{year}-W{week:02}")
}

fn zeros(id: Uuid, version: &str, week: &str, nonce: u64) -> u32 {
    let digest = Sha256::digest(format!("bragnan-install:1:{id}:{version}:{week}:{nonce}"));
    let first = digest
        .iter()
        .take(8)
        .fold(0u64, |all, byte| (all << 8) | u64::from(*byte));
    first.leading_zeros()
}

/// Finds the proof. It keeps one processor busy for a few seconds: never on a thread that serves requests.
pub fn find(id: Uuid, version: &str, week: &str, bits: u32) -> u64 {
    (0..)
        .find(|nonce| zeros(id, version, week, *nonce) >= bits)
        .unwrap_or_default()
}

/// Whether `nonce` is one, as the receiver checks it.
pub fn holds(id: Uuid, version: &str, week: &str, nonce: u64, bits: u32) -> bool {
    zeros(id, version, week, nonce) >= bits
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::datetime;

    const ID: Uuid = Uuid::from_u128(0x3f0c_1c52_8a55_4b7e_9d43_0a4f_5f0f_9c11);

    #[test]
    fn a_proof_is_for_one_number_one_version_and_one_week() {
        let nonce = find(ID, "0.10.0", "2026-W52", 12);
        assert!(holds(ID, "0.10.0", "2026-W52", nonce, 12));
        // The first one there is: it holds for another week only by chance, not this time.
        assert!(!holds(ID, "0.10.0", "2026-W53", nonce, 12));
        assert!(!holds(ID, "0.9.0", "2026-W52", nonce, 12));
        assert!(!holds(Uuid::nil(), "0.10.0", "2026-W52", nonce, 12));
    }

    #[test]
    fn weeks_are_those_of_the_calendar() {
        assert_eq!(week(datetime!(2026-12-23 10:00 UTC)), "2026-W52");
        assert_eq!(week(datetime!(2027-01-01 00:00 UTC)), "2026-W53");
        assert_eq!(week(datetime!(2027-01-04 00:30 +1)), "2026-W53");
    }
}

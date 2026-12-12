//! Passwords made on the server (ADR-0042), with the rules of the web app's generator
//! (`apps/web/src/lib/password.ts`): the platform CSPRNG, no look-alike characters (l, I, O, 0, 1),
//! every class present, no modulo bias, and a shuffle so the guaranteed characters are not first.

use aws_lc_rs::rand::{SecureRandom, SystemRandom};
use bragnan_core::error::{Error, ErrorKind};
use zeroize::Zeroizing;

const LOWER: &[u8] = b"abcdefghijkmnopqrstuvwxyz";
const UPPER: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ";
const DIGITS: &[u8] = b"23456789";
const SYMBOLS: &[u8] = b"!#$%&*+-=?@_";

/// Shortest password made here: shorter asks are raised to it.
pub const MIN_LENGTH: usize = 12;
/// Longest password made here.
pub const MAX_LENGTH: usize = 64;
/// Length when none is asked for.
pub const DEFAULT_LENGTH: usize = 20;

/// A uniformly random index below `n` (rejection sampling, so no modulo bias).
fn below(rng: &SystemRandom, n: usize) -> Result<usize, Error> {
    let n = u32::try_from(n).unwrap_or(u32::MAX);
    let limit = u32::MAX - u32::MAX % n;
    loop {
        let mut raw = [0u8; 4];
        rng.fill(&mut raw)
            .map_err(|_| Error::new(ErrorKind::Internal, "No randomness available."))?;
        let v = u32::from_le_bytes(raw);
        if v < limit {
            return Ok((v % n) as usize);
        }
    }
}

fn pick(rng: &SystemRandom, set: &[u8]) -> Result<u8, Error> {
    let i = below(rng, set.len())?;
    set.get(i)
        .copied()
        .ok_or_else(|| Error::new(ErrorKind::Internal, "Index out of range."))
}

/// A random password of `length` characters (kept between [`MIN_LENGTH`] and [`MAX_LENGTH`]) with
/// at least one lowercase letter, uppercase letter, digit and, when `symbols`, symbol.
pub fn password(length: usize, symbols: bool) -> Result<Zeroizing<String>, Error> {
    let sets: &[&[u8]] = if symbols {
        &[LOWER, UPPER, DIGITS, SYMBOLS]
    } else {
        &[LOWER, UPPER, DIGITS]
    };
    let length = length.clamp(MIN_LENGTH, MAX_LENGTH);
    let all = sets.concat();
    let rng = SystemRandom::new();
    let mut chars = Zeroizing::new(Vec::with_capacity(length));
    for set in sets {
        chars.push(pick(&rng, set)?);
    }
    while chars.len() < length {
        chars.push(pick(&rng, &all)?);
    }
    for i in (1..chars.len()).rev() {
        let j = below(&rng, i + 1)?;
        chars.swap(i, j);
    }
    let out: String = chars.iter().map(|&c| char::from(c)).collect();
    Ok(Zeroizing::new(out))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn passwords_have_every_class_and_no_look_alikes() {
        for symbols in [true, false] {
            for _ in 0..200 {
                let p = password(DEFAULT_LENGTH, symbols).unwrap();
                assert_eq!(p.len(), DEFAULT_LENGTH);
                assert!(p.bytes().any(|c| LOWER.contains(&c)));
                assert!(p.bytes().any(|c| UPPER.contains(&c)));
                assert!(p.bytes().any(|c| DIGITS.contains(&c)));
                assert_eq!(p.bytes().any(|c| SYMBOLS.contains(&c)), symbols);
                assert!(!p.contains(['l', 'I', 'O', '0', '1']));
            }
        }
    }

    #[test]
    fn lengths_are_kept_in_bounds_and_passwords_differ() {
        assert_eq!(password(4, true).unwrap().len(), MIN_LENGTH);
        assert_eq!(password(500, true).unwrap().len(), MAX_LENGTH);
        let first = password(20, true).unwrap();
        let second = password(20, true).unwrap();
        assert_ne!(first, second);
    }
}

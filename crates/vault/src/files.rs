//! Whole files under a key of their own: the archive an import came from, a member's backup (ADR-0135).
//!
//! The file is cut in parts of [`PART`] bytes, each sealed with XChaCha20-Poly1305. A part is bound to its
//! file, its place and whether it is the last one: parts cannot be moved, left out or cut off unseen. The
//! file's key is itself sealed by the [`Envelope`], as a secret is.

use std::io::{self, Read, Write};

use bragnan_core::error::Error;
use bragnan_core::token::random_bytes;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::crypto::{Envelope, Sealed, open_raw, seal_raw};
use crate::keyring::KEY_LEN;

const MAGIC: &[u8; 8] = b"BRGNFIL1";
/// What one part holds, before it is sealed.
const PART: usize = 1024 * 1024;
/// What sealing adds to a part: its nonce and its tag.
const ADDED: usize = 24 + 16;

pub struct FileKey {
    key: Zeroizing<[u8; KEY_LEN]>,
    record: Uuid,
}

fn damaged() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "the file is damaged or its key is another one",
    )
}

/// Fills `buf` as far as the source goes.
fn fill(from: &mut dyn Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match from.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(n)
}

impl FileKey {
    /// A new key for the file of a record, and its sealed form to keep beside it.
    pub fn new(env: &Envelope, tenant: Uuid, record: Uuid, purpose: &str) -> Result<(Self, Sealed), Error> {
        let key = Zeroizing::new(random_bytes::<KEY_LEN>());
        let sealed = env.seal(tenant, record, purpose, key.as_ref())?;
        Ok((Self { key, record }, sealed))
    }

    pub fn open(
        env: &Envelope,
        tenant: Uuid,
        record: Uuid,
        purpose: &str,
        sealed: &Sealed,
    ) -> Result<Self, Error> {
        let raw = env.open(tenant, record, purpose, sealed)?;
        let key: [u8; KEY_LEN] = raw.as_slice().try_into().map_err(Error::internal)?;
        Ok(Self {
            key: Zeroizing::new(key),
            record,
        })
    }

    fn bound(&self, index: u64, last: bool) -> Vec<u8> {
        let mut v = self.record.as_bytes().to_vec();
        v.extend_from_slice(&index.to_be_bytes());
        v.push(u8::from(last));
        v
    }

    /// Gives each part to `one`, which is told its place and whether it is the last.
    fn parts(
        from: &mut dyn Read,
        size: usize,
        mut one: impl FnMut(&[u8], u64, bool) -> io::Result<()>,
    ) -> io::Result<()> {
        let mut part = Zeroizing::new(vec![0u8; size]);
        let mut ahead = Zeroizing::new(vec![0u8; size]);
        let mut n = fill(from, &mut part)?;
        let mut index = 0;
        loop {
            let after = if n == size { fill(from, &mut ahead)? } else { 0 };
            one(&part[..n], index, after == 0)?;
            if after == 0 {
                return Ok(());
            }
            std::mem::swap(&mut part, &mut ahead);
            n = after;
            index += 1;
        }
    }

    pub fn encrypt(&self, from: &mut dyn Read, to: &mut dyn Write) -> io::Result<()> {
        to.write_all(MAGIC)?;
        Self::parts(from, PART, |part, index, last| {
            let sealed = seal_raw(&self.key, part, &self.bound(index, last)).map_err(|_| damaged())?;
            to.write_all(&sealed)
        })?;
        to.flush()
    }

    /// Writes the file as it was. What was written before an error is worth nothing.
    pub fn decrypt(&self, from: &mut dyn Read, to: &mut dyn Write) -> io::Result<()> {
        let mut magic = [0u8; 8];
        if fill(from, &mut magic)? != magic.len() || &magic != MAGIC {
            return Err(damaged());
        }
        Self::parts(from, PART + ADDED, |part, index, last| {
            let open = open_raw(&self.key, part, &self.bound(index, last)).map_err(|_| damaged())?;
            to.write_all(&open)
        })?;
        to.flush()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn key() -> FileKey {
        FileKey {
            key: Zeroizing::new([7; KEY_LEN]),
            record: Uuid::nil(),
        }
    }

    fn sealed(plain: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        key().encrypt(&mut &plain[..], &mut out).unwrap();
        out
    }

    fn opened(k: &FileKey, sealed: &[u8]) -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        k.decrypt(&mut &sealed[..], &mut out)?;
        Ok(out)
    }

    #[test]
    fn a_file_of_any_length_comes_back_as_it_was() {
        for n in [0, 1, PART - 1, PART, PART + 1, 2 * PART, 2 * PART + 5] {
            let plain: Vec<u8> = (0..n).map(|i| (i % 251) as u8).collect();
            let s = sealed(&plain);
            assert!(s.len() > n);
            assert!(opened(&key(), &s).unwrap() == plain, "{n} bytes");
        }
    }

    #[test]
    fn a_file_cut_changed_reordered_or_of_another_record_is_refused() {
        let s = sealed(&vec![1u8; 3 * PART]);
        let whole = PART + ADDED;
        assert!(opened(&key(), &s[..8 + 2 * whole]).is_err(), "its end is missing");
        let mut changed = s.clone();
        changed[100] ^= 1;
        assert!(opened(&key(), &changed).is_err());
        let mut moved = s[..8].to_vec();
        moved.extend_from_slice(&s[8 + whole..8 + 2 * whole]);
        moved.extend_from_slice(&s[8..8 + whole]);
        moved.extend_from_slice(&s[8 + 2 * whole..]);
        assert!(opened(&key(), &moved).is_err());
        let other = FileKey {
            record: Uuid::max(),
            ..key()
        };
        assert!(opened(&other, &s).is_err());
        assert!(opened(&key(), b"").is_err());
    }
}

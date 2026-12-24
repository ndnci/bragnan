//! No order is followed twice.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};

use crate::order::Invalid;

/// The number of the last order, on the disk before the order is followed: one is never followed twice,
/// even after a power cut.
#[derive(Debug)]
pub struct Numbers {
    file: PathBuf,
}

impl Numbers {
    pub fn new(folder: &Path) -> Self {
        Self {
            file: folder.join("last-order"),
        }
    }

    /// Keeps the number, or refuses it. An error of the disk refuses too.
    pub fn take(&self, number: u64) -> Result<Result<(), Invalid>> {
        let last = match fs::read_to_string(&self.file) {
            Ok(text) => text
                .trim()
                .parse::<u64>()
                .context("the number of the last order cannot be read")?,
            Err(e) if e.kind() == ErrorKind::NotFound => 0,
            Err(e) => return Err(e).context("the number of the last order cannot be read"),
        };
        if number <= last {
            return Ok(Err(Invalid::Again));
        }
        crate::write_whole(&self.file, number.to_string().as_bytes())?;
        Ok(Ok(()))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_number_works_once_and_only_goes_up() {
        let folder = crate::tests::folder("numbers");
        let take = |n| Numbers::new(&folder).take(n).unwrap();
        assert_eq!(take(5), Ok(()));
        for old in [5, 4, 0] {
            assert_eq!(take(old), Err(Invalid::Again), "{old}");
        }
        assert_eq!(take(6), Ok(()));
        fs::write(folder.join("last-order"), "?").unwrap();
        assert!(
            Numbers::new(&folder).take(7).is_err(),
            "nothing is followed blindly"
        );
        fs::remove_dir_all(&folder).unwrap();
    }
}

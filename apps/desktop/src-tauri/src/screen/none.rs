//! A system where the screen is not seen (ADR-0147). macOS forgets the permission of an app that is not signed at each of
//! its updates.

use bragnan_computer::answer::{Failed, Screen};

pub const POSSIBLE: bool = false;

pub async fn look() -> Result<Screen, Failed> {
    Err(Failed::NoScreen)
}

//! A system where the screen is not seen (ADR-0147). macOS forgets the permission of an app that is not signed at each of
//! its updates.

use bragnan_computer::answer::{Failed, Screen};
use bragnan_computer::order::Act;

pub const POSSIBLE: bool = false;
pub const BAND: &str = "Bragnan";

/// Nothing was seen: nothing is kept of it.
#[derive(Debug, Clone)]
pub struct Last;

impl Last {
    pub fn place(&self) -> (i32, i32) {
        (0, 0)
    }

    pub fn answered(&mut self) {}
}

pub async fn look() -> Result<(Screen, Last), Failed> {
    Err(Failed::NoScreen)
}

pub async fn act(_: Last, _: &Act) -> Result<(), Failed> {
    Err(Failed::NoScreen)
}

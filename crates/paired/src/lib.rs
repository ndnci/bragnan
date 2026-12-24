//! What the programs of a person's computer share, the terminal (ADR-0113) and the desktop app (ADR-0143):
//! they prove which instance they talk to, keep this device's tokens, and call its HTTP API.

pub mod http;
pub mod pair;
pub mod store;
pub mod text;

/// One of these programs, in its own words.
#[derive(Debug)]
pub struct Program {
    /// Its name and version, for the instance's logs.
    pub agent: &'static str,
    /// Its kind of device: a code made for another kind is refused.
    pub kind: &'static str,
    /// What to do with a code made for another kind.
    pub other_kind: &'static str,
    /// What to do while this computer is not paired.
    pub pair_first: &'static str,
    /// What to do once the instance signed this computer out.
    pub pair_again: &'static str,
}

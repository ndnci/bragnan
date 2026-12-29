//! The views of an answer (ADR-0093), on the server. An answer is Markdown with blocks of code
//! ```` ```view:<name> ```` whose body is JSON: the apps draw them, and this crate reads them for
//! everything else: it says what does not fit to the assistant that wrote it ([`problems`]), tells it
//! how a view is written ([`help`]), puts right by itself what it can ([`repaired`]), and writes an
//! answer as plain Markdown, with its charts as pictures, for chat apps, emails and notifications ([`plain`]), as a
//! document to paste ([`copy()`]), or as a copy that asks nothing of the person's account ([`still()`],
//! [`for_visitors()`]).

mod chart;
mod contract;
mod copy;
pub mod formula;
pub mod live;
mod number;
pub mod page;
mod repair;
mod scene;
mod still;
mod text;

pub use chart::Picture;
pub use contract::{LIVE, advised, help, index, names, read};
pub use copy::{Copy, copy};
pub use repair::{left_open, repaired};
pub use still::{for_visitors, still};
pub use text::{Choices, Plain, Problem, Shows, Words, mend, plain, problems};

/// An amount in a currency, as its language writes it.
pub fn money(amount: f64, currency: &str, locale: &str) -> String {
    number::write(amount, Some(currency), Some(2), locale)
}

#[cfg(test)]
mod tests;

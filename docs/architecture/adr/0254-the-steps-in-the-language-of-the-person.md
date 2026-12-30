# ADR-0254: What the steps say, in the language of the person

- Status: Accepted (2026-12-29)
- Amends: ADR-0236 (the work before the answer)
- Uses: ADR-0084 (languages)

## Context

While a request works, its list says what was done: "Searched the web: 8 result(s).", "Changed the goal “Run 10 km”.". The names of the actions were
translated already, and what came out of each was not: these sentences are written by the tools, in English, about 340 of them. What the model
thinks is in the language it likes, most often English. Somebody who speaks to Bragnan in French watched ten minutes of English go by.

Asking the model to think in another language was not chosen: models reason best in the languages they learned to reason in, and nothing here measured
that an answer would not suffer.

## Decision

**A tool still writes its sentence in English, with named holes**: `said!("Searched the web: {n} result(s).", n = 8)`. The model, the logs and the tests
read the English. The catalogs of `crates/agent/messages/` have the same sentence in every language, found by its English, so that the code stays
readable and no key is to be invented.

**It is kept in the language the person has when the step ends**, as the text of a notification is. Changing the language later does not write the past
again. A sentence that is another's (what a service answered, a title) stays as it is.

**A test holds both sides together** (`crates/agent/tests/said.rs`): a sentence of the code without its translation fails, and so does a translation that
nothing says any more, or one that lost a hole.

**A thought in another language than the person's is one line**, "Thought about it, in another language", that opens with a press. While it thinks, the
line says so. The language is told on the device from the letters and a few small words, without a model. A thought in the person's language is
shown as before.

## Consequences

- A new tool needs its sentence in 22 languages: `make translate` writes them.
- The reasons a service gives for a failure stay in the words of that service.
- Requests done before keep their English sentences.
- The terminal shows the same sentences, and the thoughts as they come.

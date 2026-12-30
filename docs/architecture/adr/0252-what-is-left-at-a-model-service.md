# ADR-0252: What is left at a model service

- Status: Accepted (2026-12-29)
- Uses: ADR-0085 (another provider takes over), ADR-0251 (their order)

## Context

People learned that an account was empty from a request that failed, or from an answer given by another model. Every service has a page for it, each with its own words, and
some limits (a window of five hours) are on no page that people keep open.

## Decision

**The card of a provider shows what is left**: the credit of the account, and a bar for each limit with a real end, with the time it is renewed. When nothing is left, it
says so in red, with what to do.

**Only what a service documents for an ordinary key is asked**: Vercel AI Gateway, OpenRouter, DeepSeek, Moonshot, Novita, ElevenLabs, MiniMax and Ollama Cloud. Nobody is
asked for a second key with more rights to see a number.

**Nothing is shown rather than something wrong.** A service that refuses, does not answer or answers in another shape leaves the card as it was, without an error. A key
without a cap has no bar: there is no total to compare with.

**A plan counted in credits of its own is a part used, never an amount** (2026-12-30). A Token Pass of 5 dollars answers `remaining: 3.40`, which people read as
3.40 dollars left; with DeepSeek V4.1 Flash it is ten times that at the list price. The table of what it covers with each model is on a page of the service only, and changes: the
card links to it instead of copying it.

**It is asked when the card is seen**, and a minute later at the earliest for everybody, a refusal included. Nothing asks in the background, and nothing decides from it:
what is empty is still tried, and the relay still answers to the refusal of the service itself.

**Only who has the key sees it**: the person for their own, administrators for those lent to everyone. What comes with a hosting is the host's business.

## Rejected

- *The addresses that websites use for their own pages* (a ChatGPT plan, for one): not documented, they change without a word, and some terms forbid them.
- *Skipping a provider that says it is empty.* Its numbers may be minutes late: a person who has just added credit would wait for nothing.
- *An amount spent, computed here.* Statistics has it. It is not what the service counts, other programs may use the same key.

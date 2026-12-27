# ADR-0196: Texts made to steer the assistant, and secrets on their way out

- Status: Accepted (2026-12-26)
- Uses: ADR-0009 (policy of tools), ADR-0157 (a switch for each feature), ADR-0193 (turns of a goal)
- Completes: ADR-0039 (outside content)

## Context

Outside content has no authority, and outgoing actions ask once some was read (ADR-0039). Three gaps are left. A text can hold orders in
characters that nobody sees: the person who checks the page finds nothing, and the model reads them. An answer that
allows a tool for good also allows it to send a private key. And a text that plainly gives orders to an assistant is
treated like any other, though it says a lot about what the request may do next.

## Decision

### Characters nobody sees

`bragnan_core::hidden` takes them out: Unicode tags, runs of variation selectors, runs of four or more characters without width, and
the marks that make letters read in another order. What writing needs stays: joiners in Persian or Hindi, emoji made of several, flags,
the variants of Chinese and Japanese characters. It applies to what the tools of outside content bring back, to documents and attached
files when their text is read, and to the names, descriptions and schemas that a connected service gives of its tools: the
person reviewed what they could see.

When those characters spell something, it is no accident: the text is marked as a trap. The words they spelled are given neither to the
model nor to the logs.

### A secret asks every time

An outgoing action whose arguments hold a private key, the key of a well-known service or the number of a payment card asks the person,
whatever they or the instance allowed. The reason is `secret`, and the card says which of the three. The detector is strict on
purpose (`redact::surely_secret`): the exact beginning and length of a key, a number with the network, the length and the last digit
of a card. `looks_like_secret`, which hides when in doubt, would ask for nothing so often that nobody would read the question any more.

### After a trap, everything that leaves asks

The step that met a trap keeps it (`trap` of its result). From then on, outgoing and critical actions of the request, of its helpers and
of the following turns of the same goal ask, with the reason `trap`, whatever was allowed. Only an address that the person gave is still
opened. The model is told that the text is a trap and to tell the person; the step shows it in Activity.

### A reading by the model, for who wants it

With the feature `trap_reader`, off by default, a short request without tools says of each text from outside whether it gives orders to
an assistant. It reads the first and the last 6,000 characters. A yes is a trap like the other. Without an answer the text is
used as it is, since the rules above hold all the same, and since a service that does not answer must not stop every request.

### Switches

`traps` (the rules) is on by default: it sends nothing and costs nothing. `trap_reader` costs one short request for each text.

## Consequences

- The answers `secret` and `trap` count for one action: they cannot be made to last.
- A key of a service that is not in the list, a password, or a secret cut in pieces or encoded, passes. The list is in
  `crates/core/src/redact.rs`. Vault secrets are not concerned: the model never has them.
- Orders in plain words are seen only by the reader, when it is on, and it can be wrong both ways.
- What is typed in the text of the model's own answer is not looked at: only actions are.

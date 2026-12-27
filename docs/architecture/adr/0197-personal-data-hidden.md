# ADR-0197: Personal data taken out before a conversation leaves for a model

- Status: Accepted (2026-12-26)
- Uses: ADR-0007 (one interface for every service of models), ADR-0092 (preferences kept with the account)

## Context

A person who uses a model of a hosted service sends it whole conversations, with what their assistant found: addresses of other people,
phone numbers, account numbers. Models on the person's own server avoid that, but need a machine many do not have. Between the
two, a good part of what is personal is not needed to answer: the model must know that a message goes to somebody, not to whom.

## Decision

### Where

In `bragnan_providers`, around the service itself, when its configuration says so (`ProviderConfig::mask`). Every conversation goes through
it: requests, helpers, titles, summaries, second opinions. No caller can forget it. What people read, what is stored and what tools
receive hold the real values.

### What

`bragnan_core::personal` recognizes email addresses, phone numbers, bank accounts (IBAN, with their check digits), and payment cards (network,
length, last digit). It also finds the first and last name of the person as they are written, and the words they list, whatever their capitals.
There is no model to find names: it would need memory, or a service that receives the text.

Each value has a stand-in that says what it is: `person001@masked.invalid`, `+999000000001`, `IBAN-001`, `CARD-001`, `Masked-001`. The
domain `.invalid` and the country code 999 belong to nobody: a stand-in that would be used by mistake reaches no one. The numbers follow the order
in which values first appear, with what changes at each call last. The same conversation therefore gets the same stand-ins again, the
prompt cache of the service still serves, and nothing has to be stored. A line of the instructions tells the model to use them as they are.

### Back

In the answer, which arrives in pieces, the end that may be the beginning of a stand-in waits for the next piece. The arguments of tool calls
get the real values before anything reads them: rules, approvals and tools see what they always saw.

### Who chooses

- Each service has a switch: its owner's, or an administrator's for a shared one, and then for everyone who uses it.
- Each person has one for every service. It leaves out the models of this server and services at a private address.

Both are off by default. The assistant tells people about it and cannot change it from a conversation.

## Consequences

- Pictures, recordings, embeddings and what is asked of services that create images or sounds leave as they are. The screen says it.
- A name that is not in the list leaves. So does an address or a number written in an unusual way.
- A model cannot use what it does not see: the country of a number, the company in an address. This is the price, and the reason why it is
  off by default.
- Past 999 values of one kind in one conversation, the others are replaced by `[hidden]` and do not come back.

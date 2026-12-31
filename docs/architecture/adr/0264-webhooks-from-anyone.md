# ADR-0264: Webhooks from anyone

- Status: Accepted
- Date: 2026-12-30
- Completes: [ADR-0014](0014-automations.md) (automations)

## Context

An automation could be started by a webhook signed Bragnan's own way. No service signs that way: only a program somebody wrote could
call it. People expect what they already use to tell Bragnan that something happened. When a call was refused, nobody knew: the service
showed an error 401, and Bragnan showed nothing.

## Decision

**The person says who calls, and Bragnan checks that service's own proof.** Five ways, in `crates/automations/src/webhook.rs`:

| Way | What proves the call | What makes it the same call again |
| --- | --- | --- |
| `github` | `X-Hub-Signature-256`, HMAC-SHA256 of the body | The signature |
| `stripe` | `Stripe-Signature`, HMAC-SHA256 of the time and the body, within 5 minutes | The id of the event, since Stripe signs again what it sends again |
| `standard` | `webhook-id`, `webhook-timestamp`, `webhook-signature` ([Standard Webhooks](https://www.standardwebhooks.com/)), or the same named `svix-*` | The id |
| `bragnan` | The way of ADR-0014, for a program of one's own | The signature |
| `address` | 32 random bytes at the end of the address | Its `Idempotency-Key` or `webhook-id`, when it has one |

- **A secret address is a choice, never the default**, and the screen says that it is less safe. Many services ask for an address and
  nothing else; without this they would go through a third service that sees everything. Bragnan makes this secret, since one that a person
  chooses could be guessed; it is shown once and left out of the logs.
- **A call that comes again is told that it arrived** (202) and starts nothing. Services take an error for a loss, try again for days,
  then turn the address off. Only Bragnan's own way still answers 409.
- **The last calls are shown to the owner of the automation**, accepted or refused, with the reason and what to do. The caller still
  learns nothing: every refusal is the same 401. What a call said is not in the list.
- **Anybody can call a public address**, so what a call leaves behind is limited: one refusal of each kind every 10 seconds, the last 20
  calls, 60 runs an hour.
- **A try** starts a run as if the service had called, without a signature: it is made by the owner, signed in.
- **What a body says is cleaned before the assistant reads it**: empty fields and the dozens of API addresses GitHub joins to each thing
  go, and 16,000 characters are read instead of 4,000, because what matters in such a call is often far from its beginning. It is still data,
  never instructions.
- **The name the service called is noted** when it is another domain of the instance than the main one, so that its address can be
  changed there before that domain goes away.

## What was not done

- A field to describe any other signature (its header, its algorithm, what is signed). Few people could fill it in, and a mistake there accepts
  forged calls. A service that is missing is added in the code, with its test.
- Creating webhooks from a conversation: a secret is made and read on its screen or in the terminal, by the person.

## Consequences

- A new way to sign is one variant of `Scheme`, its test with a known signature, its texts and its line in the terminal.
- An address that holds a secret can end in the logs of a proxy. The guide says it.

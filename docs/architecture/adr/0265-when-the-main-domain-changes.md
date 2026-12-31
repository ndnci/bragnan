# ADR-0265: When the main domain changes

- Status: Accepted
- Date: 2026-12-30
- Completes: [ADR-0075](0075-instance-domains.md) (domains of an instance)

## Context

Making another domain the main one kept every page: the former domain redirects to the new one. What is not a page was lost, and nobody
was told. The Caddy of the installer sent the same redirect to everybody, and a service that posts a webhook does not follow it, or follows
it without what it was sending. A computer that was paired refuses redirects on purpose, so it stopped working. Twilio and Google
Chat sign the address they call, so their calls by the former one were refused even when they arrived. The screen said in three general
sentences that "addresses given to other services change", without saying which services, nor which addresses.

## Decision

**The former domain goes on answering what is not a page, Bragnan notes who still uses it, and the screen lists what to change, with the exact
address, until nothing is left.**

- **The Caddyfile** redirects pages, and hands over the calls that would not survive it: anything but a read under `/api/`, what carries
  an `Authorization` header, the chat apps, the company directory, and `/.well-known/bragnan`, which says where the instance is. The cookies
  of a browser are taken off on the way: nobody is signed in on another domain than the main one, as before. The web app already handed these
  calls over behind other proxies.
- **A signature that covers the address** is checked with the domain that was really called, when it is a verified one of this instance.
  Any other name in the request is ignored, as before.
- **What still comes by another domain is noted** (`other_domain_calls`): a word of the code (`chat_sms`, `hooks`, `devices`), the domain, the first
  and the last time. Never an address, a person nor what was said. A call that was refused is not noted, since anybody could make one, and the
  same thing is written once every ten minutes.
- **What is to change is computed from what is really set** (`routes/domain_moves.rs`), in three parts: what an administrator changes at each
  service, what each person does, and what Bragnan does by itself. It is shown before the change, then stays on the screen of the
  domains until an administrator says that everything is changed. It comes back by itself if something calls the former domain again.
- **Bragnan does what it can by itself.** Telegram, Viber and Zalo get the new address when it restarts. GitHub lets an app change
  the address of its own webhooks, so Bragnan does it, with a limited number of tries. Computers and terminals follow the instance when
  both addresses prove the key they were paired with, so nobody else can send them, with their tokens, anywhere. The phone and the browser
  extension already offered it.
- **What belongs to other people is a number**, for an administrator: how many use a passkey, a key, a webhook. Not who.
- **People who have a passkey and nothing else** come first in what people do, before the change: a passkey belongs to a domain, and they
  could not come back in.

## Consequences

- An instance that changes its address loses no call, as long as the former domain leads to the server. The advice is on the screen: keep it, and
  renew it, since whoever bought it afterwards would receive what is still sent there.
- An installation made before this version gets the new Caddyfile with its update.
- Bragnan cannot change the return addresses at Google, Microsoft, Dropbox or a sign-on provider with the keys it has. The list gives the
  address to paste.
- A passkey could go on working on several domains of a list
  ([related origins](https://passkeys.dev/docs/advanced/related-origins/)). It is not done: not every browser has it, and every passkey would
  depend on the former domain for as long as it is used.

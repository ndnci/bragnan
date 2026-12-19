# ADR-0079: Virtual cards made for one purchase

Status: Accepted · Date: 2026-12-19 · Amends ADR-0054

## Context
The assistant pays with a card saved in the vault (ADR-0054): the card is reusable, its limits
are the ones the person wrote in Bragnan, and a shop that keeps the number can charge it again.
Several card issuers let an application make a card through their API, limited to an amount and
closed afterwards. A card made for each purchase bounds what any one purchase can cost, whatever
the page, the model or the shop does.

The issuers differ in almost everything: who may use them (personal or business accounts), where,
how an application signs in (an API key, OAuth, a signed device session), whether a new card needs
the person's approval in the issuer's app, and whether the card's number is ever given to a
server. The person chooses the issuer they already have. Adding an issuer must not touch the rest
of Bragnan.

Issuers with an official API for making cards, read in their own documentation: bunq, Privacy.com,
Revolut Business, Qonto, Stripe Issuing, Airwallex and Lithic. Revolut's personal accounts, N26,
Monzo and Lydia have no such API; reverse-engineered ones are out of the question.

## Decision

### Connectors: `crates/cards`
- **One trait, `Issuer`**, implemented once per issuer: `check` (the account, its currencies),
  `create` (a card for a `Spec`: amount, currency, merchant, end, idempotency key), `resume` (after
  the person's approval), `details` (number, code, expiry, read at the moment of use), `get`,
  `freeze`, `close`, and `sign_in_url`/`signed_in` for the issuers that use OAuth. A connector
  keeps its credentials and its state (a token, a session, a device installation) in `Secrets`,
  which Bragnan seals in the vault after each use when they changed. It never touches the database.
- **A catalog** (`catalog::ENTRIES`) says what each issuer is for (audience, regions, currencies),
  what connecting it asks (fields, secret or not, sandbox only) and what it can do
  (`reveals_number`, `single_use`, `approval_per_card`, `sign_in`, `sandbox`), with the page where
  the person gets credentials. The web app shows it as it is.
- **Every call goes through the egress guard** (`bragnan_net`): HTTPS only, no redirects, answers
  capped at 1 MiB, card numbers and codes held in `Zeroizing` buffers. Error answers become stable
  codes (`unauthorized`, `forbidden`, `rejected`, `unreachable`...), never the issuer's text.
- **Adding an issuer** is one module, one catalog entry and its part of the stand-in
  (`cards::testing`), a local server that plays every issuer's API as documented (authentication,
  versions, bunq's RSA signatures both ways, Revolut's Ed25519 request signatures, Qonto's strong
  customer authentication and rotating refresh tokens).

### Connections: `vault::issuers`
- A person connects at most 10 issuers (`card_issuers`, row-level security on the person). The
  credentials, the billing details a checkout may ask (holder, address) and the connector's state
  are one vault secret of kind `connector_token`; the row holds no secret. One connection is the
  default.
- Connecting checks the credentials at once; a connection that fails is kept with its reason. An
  OAuth issuer (Qonto) waits in `sign_in` until the person allows Bragnan on its site: a
  single-use `state` (its hash stored, 15 minutes) sends them back to
  `/api/v1/card-issuers/callback`, which only the person who started it can finish.
- Typing a credential again resets the connector's state and checks it; changing only the billing
  details keeps everything else.

### Cards: `vault::issued`
- **A card is recorded before the issuer is asked**, with the run, the merchant, the amount and a
  call key (one card per run, site, amount and currency, whatever the retries): a card made while
  the process stops is still found and closed.
- **A card is a vault item of kind `card`** whose sealed content is only the record's id, tagged
  `virtual-card`, with the brand and last digits in clear like any card (ADR-0054). Its number is
  read from the issuer when the item is revealed (`sources::reveal`, hence a browser fill through a
  handle, or the person's own reveal), never stored. The item cannot be edited, shared or deleted
  by hand; it expires when the card closes, and is deleted then.
- **The limit is the amount**, in the issuer's way: a spend limit per transaction or for the card's
  life, a single-use card where the issuer has one, a lifespan limit in whole units for Qonto
  (rounded up).
- **Closing**: ten minutes after the run ended, at the latest one hour after the card was made, 15
  minutes after an approval that never came, or when the person closes it. The worker looks every
  minute (`vault.cards_close`); a failure is retried with a doubling delay (1 minute to 1 hour, 12
  attempts), and a card the issuer no longer knows counts as closed. Disconnecting an issuer closes
  its open cards first and refuses while one cannot be closed.
- **Issuers that never give numbers to a server** (bunq, Qonto) still make the card, limited and
  closed the same way: the assistant hands the checkout to the person, who fills it in from the
  issuer's app.

### The assistant: `card_issue`
- Arguments: the shop's host, the amount and the currency. **Critical**: asked every time, the
  approval naming the amount and the site, unless a purchase rule the person wrote covers that site,
  currency and amount (ADR-0054). The payment itself still goes through `pay`, its rule or its
  approval, and the page's amount check.
- It returns a vault handle bound to the run, to `browser_act` and to the shop's site, like a saved
  card; `find_credentials` never hands a virtual card to another site.
- When the issuer wants the person's approval (Qonto's strong customer authentication), the tool
  waits up to 150 seconds, then tells the model to call again with the same arguments, which
  continues the same card.

### Tests and local trials
- `BRAGNAN_CARD_ISSUERS_URL` points every issuer at a stand-in (`{url}/{issuer}`), on loopback
  only and refused in production; `cargo run -p bragnan-cards --features testing --example
  stand_in` starts one.
- Webhooks from issuers are not used: Bragnan closes its cards itself and asks the issuer for a
  card's state when it needs it.

## Consequences
- What a purchase can cost is bounded by the issuer, outside Bragnan, even if every check in
  Bragnan were bypassed.
- Card numbers pass through the instance's memory at the moment of a fill, as for saved cards; an
  instance that reads them (Privacy.com, Revolut Business, Stripe Issuing, Airwallex, Lithic) is in
  the card data flow the issuer's terms describe. The guide says who may use which issuer, and
  that business accounts are not for personal spending.
- Each new issuer is a module and a catalog entry; nothing else changes.

## Alternatives considered
- **Storing the number of an issued card in the vault**: simpler, but a stored number outlives the
  card's purpose. Reading it at use keeps nothing.
- **One generic HTTP template per issuer** (described in data): the issuers' signing schemes, OAuth
  and strong customer authentication are code, not configuration.
- **Issuer webhooks to close cards on payment**: they need a public address and add a second path
  of truth; the close job and single-use cards already bound the exposure.

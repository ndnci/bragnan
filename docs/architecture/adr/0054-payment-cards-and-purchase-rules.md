# ADR-0054: Payment cards and purchase rules

Status: Accepted · Date: 2026-12-14 · Amends ADR-0006, ADR-0009, ADR-0028 and ADR-0041

Amended by ADR-0079: the assistant may also pay with a virtual card made at the person's card
issuer for one purchase (`card_issue`), covered by the same purchase rules.

## Context
The assistant can sign in on a site with a saved login it never sees (ADR-0041), but it cannot
pay. A request such as "order more printer ink" stops at the checkout: the person takes over the
browser (ADR-0029) and types their card. People also keep their cards in their password manager;
until now the vault import skipped them (ADR-0048 lists them as "left out").

A payment is the most consequential thing the assistant can do in a browser: money leaves, often
for good. Three things must hold together:

- the model never sees a card number, its security code or its expiry, like any vault value;
- nothing is bought without the person's say, either right now (an approval) or ahead of time
  (a rule they wrote, for a site, a product, an amount and a period);
- what the bank asks of the person (3-D Secure, a confirmation in their banking app) stays theirs.

## Decision

### Cards in the vault (amends ADR-0006)
- **A new item kind, `card`**, encrypted like every vault item: one data key per item, wrapped by
  the tenant key, never stored in clear (ADR-0006). Its fields are `number`, `expiry`, `cvc`,
  `holder`, `address_line1`, `address_line2`, `city`, `postal_code`, `region`, `country` and
  `notes`. The number must pass the Luhn check and have 12 to 19 digits (it is kept as digits
  only); the expiry is kept as `MM/YYYY` (typed as `MM/YY`, `MM/YYYY`, `YYYY-MM`…); the code has 3
  or 4 digits; the country is a two-letter code.
- **Clear metadata: the brand and the last four digits only** (`{"card": {"brand": "visa",
  "last4": "1111"}}`), so the person and the model can tell cards apart. Nothing else of the card
  is in clear, in the database, the logs, the events or the prompts; the redaction of payment card
  numbers (`bragnan_core::redact`, Luhn) still applies everywhere else.
- **Imports and exports keep cards** as `card` items: Bitwarden JSON (type 3), 1Password 1PUX
  (category `002`), Proton Pass JSON (`creditCard`) and 1Password Connect (`CREDIT_CARD`, also for
  a connected source, ADR-0048). The Bitwarden JSON export writes them back as type 3. CSV formats
  have no card columns and stay as they were.
- **The cloud control plane never holds the vault key** (ADR-0035): cards live in the instance's
  vault like any item, and nothing about them crosses the cloud contract.

### Cards in the browser (amends ADR-0041)
- **`find_credentials` with `for: payment`** gives handles to the person's cards (any card, a card
  is not tied to a site), each bound to this run, to `browser_act` and to the shop's site, like a
  login handle. Handing out a card is asked every time (critical) unless a purchase rule covers
  that site (below); the approval names the site.
- **`browser_act` `type` with `secret: {handle, field}`** fills a card field: `number`, `expiry`
  (`MM/YY`), `expiry_month`, `expiry_year`, `cvc`, `holder` or a billing address field. As for a
  login, the server resolves the handle for the page's site and the driver checks the site again
  right before filling. Payment forms usually live in a frame of the shop's payment provider: when
  the page itself has no matching field, the driver looks in the page's frames. The card goes to
  the shop's page and the frames it embeds, never to a page of another site.
- **The driver keeps card values out of what it returns.** Once a card field is filled, page reads
  hide those values (and any card number the page shows, by the Luhn check); screenshots are
  refused and recording captures skipped while a card value is still in a field of the page.
- **A filled card can only be paid with `pay`.** While a card value is in a field of the page, a
  `click`, a `press`, a `select`, a `back` or a `type` with `submit` is refused: the next step that
  can pay must be `pay`, so no payment goes through without its approval or its rule.

### Paying: `browser_act` `pay` (amends ADR-0009 and ADR-0028)
- **`pay`** clicks the element that pays (named like any target) and says what is bought: `amount`
  (a decimal number), `currency` (ISO 4217) and `product` (what the person gets, in words). It is
  **critical**: asked every time, the approval naming the amount, the currency, the product and
  the site; "always allow" is not offered (ADR-0009).
- **The page must show the amount.** Right before clicking, the driver reads the page (and its
  frames) and refuses when that amount does not appear in it, written in any usual form (`49.99`,
  `49,99`, `1 234,50`, `1,234.50`), or when neither the currency code nor its symbol appears. The
  model cannot get an approval or a rule for one amount and pay another.
- **Purchase rules** are the person's standing approvals, written on the vault's Purchases screen
  and never by a tool (what the model writes never widens its own scope, ADR-0009): a **merchant
  site** (the host and its subdomains), optionally a **product** (words that must appear in the
  page or its address), a **maximum amount** in one **currency**, optionally an **expiry date**
  and a **monthly cap** (what the rule may spend in a calendar month, UTC). A `pay` that one active
  rule covers (same site, product shown, same currency, amount at most the maximum, under the
  monthly cap with this amount) goes through without asking, and so do the card handles and card
  fills on that site. Anything else asks.
- **The cap is enforced in the database**: the rule is locked while the amount is reserved, so two
  runs cannot both use the last room under a cap. Amounts are kept in hundredths of the currency
  unit.
- **Every purchase attempt is recorded** (`purchase_attempts`): site, product, amount, currency,
  the rule that covered it (or the person's approval), and what happened: `asked` (and then
  approved, declined or left unanswered, from the approval), `approved`, `submitted`,
  `bank_confirmation` or `failed`. The person sees them on the Purchases screen. A retried call
  updates its own record (the call's idempotency key), it never adds a second one.
- **A tool may hold a standing approval.** `Tool::standing_approval(ctx, args)` is asked when the
  policy would ask: it says whether a rule of the person covers this very call (and may record the
  call). Only `find_credentials` (cards) and `browser_act` (card fills, `pay`) answer yes, and only
  from purchase rules. It is the only path by which a critical call goes through without an
  approval; denials (`deny` rules) are never overridden.

### Card limits
- **The owner of a card sets its limits** on the Purchases screen, never a tool: what the
  assistant may pay with it **per payment**, **per day**, **per week** (from Monday), **per
  month** and **in all**, in any combination, in one currency (`card_limits`, one row per period).
  Day, week and month follow the card owner's time zone.
- **The card of a payment** is the vault card the assistant filled on that site during the request
  (a used handle of the run whose site matches the page). Each attempt records it (`card_id`).
- **Over a limit, a payment is refused, never asked**, whoever would approve it. A new hook,
  `Tool::refusal(ctx, args)`, runs before the policy and any standing approval: `browser_act`
  `pay` answers with what the model is told when the card's limits refuse the amount, the attempt
  is recorded as `failed` (`card_limit`), and the person is never asked. `pay` checks again right
  before clicking, so an approval given before the limit was reached cannot pay past it.
- **What a rule may still cover.** A purchase rule covers a payment only when the card is known and
  within its limits, or when no card the person may use has limits. An unknown card (none filled,
  or several on the site) or limits in another currency (no conversion is guessed) make the
  payment asked.
- **Counted for everyone who uses the card.** A card shared with someone binds them too: they read
  its limits (never change them), and what they pay counts. The sum comes from `card_spent()`, a
  `SECURITY DEFINER` function that returns only a total, only for a card the caller may see.
  Reserved, paid and bank-confirmation amounts count; failed and unanswered ones do not. The
  check holds a transaction-level advisory lock on the card, so two payments never share the
  last room under a limit, whoever makes them.

### The bank's confirmation is the person's
- After `pay`, and before any following action, the driver looks for a bank confirmation:
  a frame of a 3-D Secure page (its address or name), or the usual wording ("3-D Secure",
  "Verified by Visa", "Mastercard Identity Check", "SafeKey", "confirm in your banking app"…).
  While it is there, every action of the assistant on the page is refused, and the result says to
  call `browser_handover`: the person confirms in the live view (ADR-0029) or in their bank's app,
  then the assistant gets the page back. The assistant never types a one-time code from a bank.

### Advice
- The guide advises a **virtual card with a spending limit** (many banks offer them) for the
  assistant's purchases, and rules as narrow as the need: one shop, one product, a small amount,
  an expiry date.

## Consequences
- A purchase is either approved by the person when it happens, or covered by a rule they wrote;
  in both cases the page shows the amount, and the bank's own check stays with them. A card's
  limits bound both: nothing past them is paid with that card, and nothing past them is asked.
- A shop that keeps the person's card on file needs no card from the vault: `pay` is still the
  way to place the order, and the tool's description says so, but the assistant could click a
  shop's "Buy now" with `click` there (a `browser_act` call, sensitive, asked unless the person
  allowed it). Rules and records cover purchases made with `pay`.
- Card values pass through the driver's memory and the page, as passwords do (ADR-0041): a page
  script of the shop sees them, as it would if the person typed them.
- Detection of bank confirmations is a heuristic: a check it does not recognize leaves the
  assistant on a page it cannot use, and the model is told to hand over when a page asks for a
  code or a confirmation it cannot give.

## Alternatives considered
- **Payment APIs or network tokens instead of the card itself:** the cleanest way to pay, but
  shops take cards in their own checkout; a future connector may add them.
- **Rules a tool can create:** rejected, a model could then approve its own purchases.
- **Letting the model see the last digits only and typing the rest by the person:** that is the
  takeover the feature replaces; it stays available with `browser_handover`.

# Virtual cards

When the assistant pays on a site, it can use a card it makes for that purchase alone instead of
one of your saved cards. The card is made at a card issuer you connect. Its limit is the amount
of the purchase, it works for that purchase only, and it is closed once the request is over. If a
shop keeps the card or the page lies about the price, the most that can be charged is the amount
you approved.

Connect an issuer in **Vault → Purchases → Virtual cards → Connect an issuer**.

## Which issuers

Bragnan uses each issuer's official API only. Pick the one you already have an account with.

| Issuer | For | Where | Bragnan fills the card | Notes |
|---|---|---|---|---|
| bunq | Personal and business accounts | EEA | No: you fill it in from the bunq app | An API key from the bunq app; a free sandbox |
| Privacy.com | Personal accounts | United States | Yes | Single-use cards; the API needs a plan that includes it |
| Revolut Business | Business accounts | UK, EEA, United States | Yes | An API key from the Business API settings; cards for one team member, given by email |
| Qonto | Business accounts | France, Germany, Italy, Spain | No: you fill it in from the Qonto app | You allow Bragnan on Qonto's site; you approve each card in the Qonto app |
| Stripe Issuing | Business accounts | United States, UK, EEA | Yes | Stripe must have approved Issuing for your account; single-use cards |
| Airwallex | Business accounts | Australia, Canada, EU, Hong Kong, New Zealand, Singapore, UK, United States | Yes | Single-use cards |
| Lithic | Business accounts | United States | Yes, for programs Lithic allows to read card numbers | Single-use cards |

Revolut's personal accounts, N26, Monzo and Lydia have no API for making cards, so they are not
in the list.

**Business accounts are for business spending.** Paying for personal things with a company card
breaks the terms of most business accounts. Bragnan warns you when you connect one.

## Connecting one

1. Click **Connect an issuer** and type the issuer's name.
2. The window shows where the issuer works, the currencies of its cards and what it can do. A
   link leads to the page where the issuer gives you credentials.
3. Choose **Live**, or **Sandbox** to try it without paying, where the issuer has one.
4. Paste the credentials. Add the billing details a checkout may ask for (name on the card,
   address), if you want the assistant to fill them in.
5. Bragnan checks the credentials with the issuer before saving them. If the check fails, the
   connection is kept with the reason, so you can fix it with **Edit** and **Check**.

For Qonto, the next step happens on Qonto's site: you allow Bragnan there and come back to the
vault.

The first issuer you connect is the **default**: it is the one the assistant uses. Change it with
**Make default**.

## What happens at a checkout

1. The assistant asks you for a virtual card, naming the amount and the site. If a purchase rule
   you wrote covers that site and amount, it does not ask.
2. Bragnan asks your issuer for a card limited to that amount. With Qonto, you approve the card
   in the Qonto app; the assistant waits up to a few minutes.
3. The browser fills the card in on the shop's site. The card's number is read from the issuer
   at that moment, never shown to the model and never saved by Bragnan. With bunq and Qonto, whose
   APIs never give card numbers to a server, the assistant hands the checkout to you and you fill
   the card in from the issuer's app.
4. The assistant pays as with any card: the page must show the amount, and your bank's
   confirmation (3-D Secure) comes back to you.
5. The card is closed ten minutes after the request ends, and at the latest one hour after it was
   made. A card you never approved in Qonto is dropped after 15 minutes. If the issuer does not
   answer, Bragnan tries again for several hours, waiting longer each time.

**Cards made** lists every card with its amount, its site, its last four digits and its state. You
can close an open card yourself. Disconnecting an issuer closes its open cards first.

## Your data

- Credentials and billing details are encrypted in the vault, like your passwords.
- A virtual card appears in the vault while it is open. It cannot be edited, shared or deleted by
  hand. Revealing it reads the number from the issuer, and the reveal is recorded.
- The model only gets a handle that works on the shop's site, for the current request.

([ADR-0079](../architecture/adr/0079-virtual-cards.md))

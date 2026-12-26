# ADR-0169: Bragnan in the person's own browser

- Status: Accepted (2026-12-25)
- Amends: ADR-0034 (the browser extension, which only shared a page)
- Completes: ADR-0144 (the person's own computer), ADR-0151 (the browser of the assistant)

## Context

The assistant has a browser of its own, in the sandbox. It is not signed in anywhere until the person takes it over, and
some sites refuse it. What people ask for is often behind a session that is open already, in the browser in front of them:
an order to follow, a message to answer, a form to fill in.

Acting there is acting in their name, with everything their sessions open. A page that the assistant reads could try to have it
write, buy or send something. ADR-0034 had left the extension without any access beyond the page being shared.

## Decision

### A browser is a computer that has only sites

The extension connects as a computer does (ADR-0144): a session of its own kind that reaches the four operations under
`/api/v1/computer` and nothing else, a connection that the browser opens, orders signed by the key pinned when it was
paired, one at a time, a number that never works twice, a line for each in **My computers**. `system` is `browser`, and its
rights are a list of sites; the instance refuses anything else from a browser, and a site from a computer. Nothing was written
twice on the server: the same tables, the same stream, the same approvals.

Two tools, `my_browser_read` (the tabs of allowed sites, open a page, read one) and `my_browser_act` (press, fill, choose,
scroll, go back), put at stake something no mode of autonomy answers for (`Stake::Person`).

### The browser decides

The person allows each site in the extension, and nowhere else: neither a conversation nor the instance adds one. For each one:

- **read**, or **read and act**;
- who asks: this browser (the first choice), Bragnan, or nobody **to read**.

Acting always asks. So does opening an address once the request has read something from outside: an address can carry what
was read to its site. A yes holds for that request and that site, for 15 minutes at most; the yes to act covers reading, and
not the other way round.

A site is a host: `mail.example.com` is not `example.com`. `www.` is the one exception, because people do not see it. The browser
itself asks for the access to the site when it is added, and takes it back when it is removed: the extension cannot read
another one, whatever it is asked. It holds neither `tabs`, `history`, `cookies` nor `<all_urls>`, as before.

The rules exist twice, in Rust to know when the app asks and in TypeScript where they count.
`contracts/browser-orders.json` holds the cases that both are tested with.

### In a page

- What can be used is numbered. An act names the number and the name that were told, and nothing is done when what is there is
  not that any more.
- A field for a password, a code or a bank card is never read nor filled, and a form that holds one is not sent: the person does it.
  This goes by the type of the field and by what it says of itself; a page that names such a field in another way is not
  recognized, which the guide says.
- A frame around the page says that Bragnan uses it, with a button that stops everything until the person starts it again.
  The page can neither read that frame nor press its button.
- A page that led to a site that is not allowed is not told, only that it left.
- Private windows are left alone.
- What a page says is outside content (ADR-0039).

### Off until an administrator turns it on

The feature `your_browser` (ADR-0157) is off and sensitive: it is turned on from its screen, never from a conversation.

## What it does not do

- **No picture of the page.** The browser gives one only with access to all sites, or after a click of the person. The text
  and what can be used are enough for most pages; the screen of the computer (ADR-0147) shows the rest.
- **Nothing inside a frame of another site**: a payment form is often one, which suits us.
- **An instance that is broken into** could read the sites that do not ask to be read, and act on a site for as long as a yes
  holds. It cannot add a site, nor reach a password.

## Considered

- **Copying the sessions to the assistant's browser**: the riskiest path, already refused by ADR-0034.
- **The debugging protocol of the browser** (`chrome.debugger`): real clicks and pictures, but access to every page, a
  warning over all windows, and nothing of the kind in Firefox.
- **A protocol of its own for browsers**: the same guarantees to write and to prove a second time.

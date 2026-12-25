# ADR-0152: Sites that remember the person

- Status: accepted
- Date: 2026-12-25
- Amends: ADR-0028 (a browser in the code sandbox: "nothing persists between requests")

## Context

The browser of the assistant started empty for each request. Somebody who signed in to a site, typed the code their
phone received and answered a CAPTCHA did it all again the next day, and the site saw a browser it had never met, which
is one of the things that make it ask for a person.

## Decision

- **What a site leaves is kept, for one person**: its cookies and its local storage, sealed by the vault's envelope
  (one row per person and site, `browser_sites`). On from the start: it is what every browser does, and the person signs in
  by themselves or with a login they gave.
- **Given back one site at a time**, when the assistant opens that very site. The rest stays sealed: a page of one site
  cannot use the session of another, whatever it makes the assistant or the browser do. A site is a registrable
  domain, by the public suffix list compiled into the server.
- **Only sites that were visited.** What advertisers and trackers leave on their pages is dropped.
- **Never shown.** The model, the logs, the answers and the app get the name of the site at most. The controller of the
  sandbox carries it, as it carries what is typed.
- **A private request neither uses it nor adds to it** (ADR-0118), like the private window of any browser.
- **The person sees the list** in My Bragnan → Assistant → Sites that remember you: when each site was last opened,
  **Forget**, **Forget all**, and a switch that also forgets everything. A site is forgotten 90 days after its last use; 200
  at most.
- **Kept when it matters**: when the person gives the browser back, when the browser closes, and now and then while the
  request works, since the controller closes an idle browser without a word.
- **The permissions do not change.** Opening a site and acting on it are asked as before (ADR-0039, ADR-0097); a payment
  still has its own step (ADR-0054).

## Considered

- **The whole profile of Chromium** on a volume: every site at once in every browser, two browsers of the same person in
  each other's way, and files of a browser that untrusted pages wrote to.
- **All the sites given back when the browser starts**: links from one site to another would find it signed in, and so
  would a page that wants to use it.
- **IndexedDB too**: a few sites keep their session there. It is large and slow to put back; those sites ask to sign in
  again.

## Consequences

- Whoever holds the master key and the database holds sessions, as they hold passwords.
- A site opened by a link from another one does not know the person: the assistant opens its address by itself.
- Not in a member's backup: a session changes with use, and an old copy does not work.

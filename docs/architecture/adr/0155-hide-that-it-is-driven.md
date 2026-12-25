# ADR-0155: A browser that hides that it is driven, when its administrator asks

- Status: accepted
- Date: 2026-12-25
- Amends: ADR-0028 (a browser in the code sandbox), ADR-0151 (a real browser), ADR-0153 (the browser is chosen)

## Context

ADR-0151 made the browser of the assistant an ordinary one, and left the marks by which a page sees that a program drives
it: `navigator.webdriver`, and what Playwright does to a page to work in it. Some sites refuse on these marks alone, whatever
the browser does there. ADR-0151 said that hiding them is a choice that belongs to whoever runs the instance, and gave
them no way to make it.

## Decision

- **A switch of the instance**, `browser_camouflage`, off unless an administrator turns it on. It is no browser of its own in
  the list of ADR-0153: it applies to the two complete ones, `full` and `chrome`, and says so with the others.
- **It leaves marks out and makes nothing up.** Patchright, which is Playwright with those marks removed (Apache-2.0), takes
  the place of Playwright to start and drive the same browser. The browser still says what it is, a Chromium or a Chrome
  on Linux, with the screen, the language and the time ADR-0151 gave it. No other device is imitated.
- **The same image.** Patchright is 14 MB in the images of the browsers, and nothing is downloaded when the switch is
  turned on. It has to ask for the same Chromium as Playwright: a test compares both, and the two versions change together.
- **What it puts at stake is said first.** The terms of many sites forbid programs: they may block the address of the
  server, or close the account the assistant signs in with. The screen says so before the switch is on, and as long as
  it is.
- **Never from a conversation.** The assistant can open the screen for the person; it cannot turn the switch on, and nothing
  it reads in a page can.
- **Never by default nor recommended**, neither by the installer nor by the screen.

### Still refused, with the switch on too

Everything ADR-0151 refuses: services that solve CAPTCHAs, answering in the place of a person, getting round a sign-in, a payment
or the ban of an account, and trying again and again. A site that asks for a person still gets one, and a site that says it
is asked too much is still left alone.

## Considered

- **Camoufox**, a Firefox changed to pass for other computers. It makes up a device, which is what we do not want to do. It is
  also 1.7 GB for each processor, still a beta, and not driven by CDP: the live view and taking over would have to be made
  again.
- **One more browser in the list.** There would have been two, one for Chromium and one for Chrome, that differ from the
  others by one property.
- **The choice of each person.** What is at stake is the address of the server, which everyone shares.

## Consequences

- **Measured** on 2026-12-25, from one address at home (amd64), three times each in turn, how often a page opened:

  | | Chromium | Chromium, hiding it | Chrome | Chrome, hiding it |
  |---|---|---|---|---|
  | A classified ads site (DataDome) | 0 of 3 | 0 of 3 | 3 of 3 | 3 of 3 |
  | A search engine | 0 of 3 | 2 of 3 | 0 of 3 | 3 of 3 |
  | A forum (its page stayed on "Loading") | 0 of 3 | 3 of 3 | 0 of 3 | 3 of 3 |
  | A demonstration page of Cloudflare's check | 0 of 3 | 3 of 3 | 0 of 3 | 2 of 3 |
  | Four other sites | 0 of 12 | 0 of 12 | 0 of 12 | 0 of 12 |

  Sites that open for Chromium as it is open with the switch too. The memory is the same, within what changes from one time to
  another.
- What was refused by the address of the server is still refused: that is what one's own browser (ADR-0154) and the ways out
  (ADR-0137) are for.
- Sites change what they look at: these figures will not last, in either direction.
- The same test of the driver runs with and without the switch (`crates/sandbox/tests/browser.rs`).

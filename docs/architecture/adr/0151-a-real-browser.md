# ADR-0151: A real browser, and what we still refuse

- Status: accepted
- Date: 2026-12-25
- Amends: ADR-0028 (a browser in the code sandbox), ADR-0137 (ways out)

## Context

The assistant browsed with the headless shell of Chromium: no window, no fonts but Playwright's, English and UTC for
everybody. Many sites refuse such a browser at the door, before knowing what it comes for, and some draw their pages
differently for it. When a site asked whether a person was there, the assistant read "HTTP 403" and tried again.

ADR-0028 said "no evasion of bot detection". It ruled out two different things in one sentence: hiding what the browser
is, and being an ordinary browser.

## Decision

### An ordinary browser
- **A complete Chromium with a window**, on a virtual screen inside the container (Xvfb), with fonts for the languages
  pages are written in. Playwright drives it, as before.
- **In the language and at the time of the person** (`BROWSER_LOCALE`, `BROWSER_TIMEZONE`): the only variables a browser
  session takes, checked by the controller.
- **It does not lie about itself.** It says that it is a Chromium on Linux, which it is, and leaves
  `navigator.webdriver` as it is. No made-up user agent, no borrowed device.
- **The image holds Chromium only**, on the same Debian as the others, at the version `services/browser/package.json`
  asks for: it is written once. Playwright's own image also had Firefox and WebKit.

### A site that asks for a person gets one
- The driver recognises the pages that show nothing before a person answers (Cloudflare, AWS WAF, Google, DataDome,
  HUMAN, Imperva) and the boxes inside a page (Turnstile, hCaptcha, reCAPTCHA with something to tick). The kind of
  reCAPTCHA nobody sees asks nothing, and is not told.
- It waits ten seconds at most: these pages often leave by themselves with an ordinary browser.
- Then the assistant is told who asks, and what to do: hand the page to the person, or look elsewhere. It never answers in
  their place. The names it reads are ours, never words of the page.
- **It does not insist.** A site that asked three times is not opened again in that browser, until the person took over. A
  site that says "too many requests" is left alone for as long as it says, a minute without a word, half an hour at
  most; a way out is never proposed for that. A short pause comes before each thing done on a page.

### Still refused
- Services that solve CAPTCHAs, whoever pays them.
- Getting round a sign-in, a payment, or a ban of an account.
- Trying again and again.

## Considered

- **Chromium's new headless mode**, complete but without a window. Lighter; sites still tell it from an ordinary browser.
- **Hiding that the browser is driven, for everybody.** It is against the terms of many sites, and a choice that belongs to
  whoever runs the instance.

## Consequences

- **Measured** on 2026-12-25, on one computer at home (amd64, 1.5 GB for the container), the same seven public pages one
  after the other, before and after:

  | | Headless shell | Chromium with a window |
  |---|---|---|
  | Image | 2.61 GB (three browsers) | 1.65 GB |
  | Memory once started | 403 MB | 502 MB |
  | Memory, highest | 798 MB | 1,043 MB |
  | Says "HeadlessChrome" | yes | no |
  | A Cloudflare challenge, Google's search | a person is asked for | a person is asked for |

  A page that checks more than the name of the browser still asks for a person: this decision does not promise to pass,
  it promises to say so. The address of the server counts as much as the browser (ADR-0137).
- A server with little memory is better served by the lighter one: which browser an instance uses becomes a choice.
- `docs/security/threat-model.md` and `docs/operations/sandbox.md` say the new rule.

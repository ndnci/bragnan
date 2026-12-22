# ADR-0109: Opening an address asks apart from sending something out

Status: Accepted, amended by [ADR-0117](0117-approvals-in-one-go.md) · Date: 2026-12-22 · Amends [ADR-0039](0039-outside-content-raises-the-bar.md),
[ADR-0097](0097-modes.md), [ADR-0099](0099-research-tools.md)

## Context
An address can carry data out (`https://example.com/?q=<secret>`), so reading a page counts as an outgoing action,
and one setting covered both: "sending something out after reading from outside". Two things followed. People who
wanted to be asked before an email leaves were also asked at each page the model opened by itself, one address at
a time, and even for an address they had just written. And the text of the setting said nothing of it.

## Decision
- **An address the person wrote is theirs to open.** In the messages they typed in the topic, compared exactly:
  only `https://`, `www.` and a last `/` may differ. What an automation, a program or the assistant itself
  asks in their name does not count.
- **Opening has a setting of its own**, `ask_open`, for the calls that only open an address (`web_read`,
  `browser_open`; `Tool::opens`). `ask_outside` keeps sending, publishing and installing. The migration copies the
  value an instance had, so nothing changes by itself.
- **A site can be accepted for the request.** The approval names the site and offers "this site, for this request":
  its other addresses then open without asking, until the request ends. It makes no lasting rule.
- **An approval asked because of what was read no longer offers "always" or "for 24 hours"**: it asked again
  whatever the rule was.

## Alternatives considered
- **Accepting the whole site of an address the person wrote.** Rejected: on a site where others can read what is
  asked, `site/?q=<secret>` is enough to leak.
- **A lasting list of trusted sites.** Rejected for now: the same leak, for every later request.

## Consequences
- Fewer questions when the assistant follows links or reads what it was given; the same ones for what it makes up.
- A site accepted for a request can be sent what that request knows. The card says that an address can
  carry data out.

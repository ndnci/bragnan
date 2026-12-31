# ADR-0278: Protecting the sign-in

Status: Accepted · Date: 2026-12-30 · Amends ADR-0017

## Context
The sign-in had one limit: ten tries in five minutes, for an address and for an account, successes included. It could not be changed, nobody
could see it, and it had two faults. Anyone who typed the email of somebody ten times kept that person out for five minutes, as often as they
liked. And a patient program had 2,880 tries a day for each account.

People who open their instance to the Internet asked for a captcha, and found no page about any of this.

## Decision
- **Failures are counted, for the address and for the account.** Too many mean a wait, twice as long each time, up to an hour. A sign-in that works
  clears the account, but gives the address back only its own try: otherwise somebody with an account here could guess the passwords of
  others between two sign-ins.
- **A device that signed in before has a count of its own.** A signed cookie names the account by a hash. What strangers do with an email never
  keeps its owner out. The cookie opens nothing: it only chooses which count applies.
- **The check against robots is a setting, off by default**, passed before the password is looked at. By default it is asked for only after two
  failures, and never from a known device then.
- **Bragnan's own is the recommended one**: the browser looks for a number whose hash begins with 18 zero bits, about a second of work. It asks nobody
  outside, needs no account, and works without a third-party program on the page where passwords are typed. It slows down guessing at
  scale; it does not prove that a person is there, and the page does not say so.
- **Turnstile, hCaptcha, reCAPTCHA v2 and Friendly Captcha** for those who prefer one. One closed list, in the code: an address for the check is never
  typed. reCAPTCHA v3 and Enterprise are left out: they give a score, which means choosing who is refused without telling them why.
- **An outside check is shown in a frame of its own**, `/robot-check`, whose policy lets in that service alone. The policy of every other page is unchanged.
  The frame has the origin of the instance, because these services check for which site they are asked: it separates policies, it does not
  protect the page from the service. The setting says so.
- **It never locks everybody out.** An outside service is saved only after it was passed once in the window of the setting. When it does not
  answer or refuses its key, Bragnan's own takes its place for five minutes, and Health says it. `bragnan admin robot-check-off` turns it off
  from the server.
- **A blocked box does not weaken the check**: the browser cannot ask for the replacement. Other ways to sign in remain.
- **The address of visitors is not sent** to the service, which makes that field optional.
- **The assistant changes none of it.** It says where the page is; changing it asks for a recent sign-in or the password.

## Consequences
- Counts are in memory: they are lost at a restart, and several API servers count apart.
- An office behind one address shares its wait. An administrator can let it in, and known devices are not concerned.
- `429` answers now say how long to wait, in `Retry-After` and in `retry_after`.
- A program that signed in with a password meets the check too. API tokens do not.

# ADR-0061: Outgoing email set in the app, and tests that tell the truth

Status: Accepted · Date: 2026-12-17

## Context
Email notifications needed `BRAGNAN_SMTP_*` in the environment, so a fresh install showed a switch
that was off with nothing to click. "Send a test" answered "sent" as soon as the notification was
stored: with every channel off, with a device the push service had dropped, or when that service
refused the message. A second click within the same minute did nothing.

Web Push also failed on local installs. The VAPID contact (`sub`) defaulted to the public URL, and
RFC 8292 asks for a `mailto:` or `https:` one. Apple documents a refusal (`BadJwtToken`) for a
subject that is neither, which is what `http://localhost:3100` is.

## Decision
- **One account for the instance's own email**, set in Administration → Outgoing email. It is
  stored in `instance_mail`: one row, no policy for the application role, written by two database
  functions that check the administrator, with the password sealed by the vault. The password is
  never returned, and a kept one is never reused for another server or user name.
- **One place decides the source**: `bragnan_notify::outgoing::Outgoing::load`. The environment
  wins when it is set, and the section is then read-only and says so; otherwise the app's account.
  Another source (a relay service, Bragnan's own mail server) is one more case there.
- **No restart.** The API and the worker read the account when they need it.
- **The rules of mail accounts apply**: checked before it is saved, through the egress guard,
  encrypted unless the server is listed in `BRAGNAN_MAIL_PRIVATE_HOSTS`. A relay named in the
  environment is the operator's choice and may be private.
- **A test is refused when nothing can deliver it** (`no_channel`), and the interface says why
  before the click. Otherwise it is a real notification handed to the worker at once, outside
  quiet hours, the minute's duplicates and retries.
- **Results are kept per device** in `notification_deliveries.outcomes`: its name, delivered or
  not, a stable reason and the status the service answered. The interface reads them until the
  worker is done. "Handed to the push service" is all a server can know; only when this
  browser's service worker reports the message does the interface say that it arrived.
- **A contact push services accept.** It is the public URL only when that is an `https:` address
  with a public name; otherwise the project's page. `BRAGNAN_PUSH_CONTACT` still wins.
- **Turning notifications on always makes a new subscription**, because a browser may keep
  handing back one that its push service has ended.

## Consequences
- The setup assistant has the same step for administrators, in advanced mode.
- A push service that refuses messages sees the project's page as the contact of instances that are
  not public. An operator who wants to be reached sets `BRAGNAN_PUSH_CONTACT`.
- The list of devices has a fingerprint (a truncated hash) of each browser's endpoint, so a browser
  recognizes itself. The endpoint itself is still never returned.

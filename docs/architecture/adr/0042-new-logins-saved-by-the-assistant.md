# ADR-0042: New logins saved by the assistant

Status: Accepted · Date: 2026-12-12

## Context
With ADR-0041 the assistant signs in with saved logins, but it cannot sign up: a new account
needs a new password, and a password the model writes goes through the model, the run's steps
and the history. Asking the person to make the account by hand defeats the request.

## Decision
- **`create_credential`** (write, sensitive: asks first by default) saves a new login in the
  person's own workspace. The model gives the site, the username and, only when the site needs
  it, the length (12 to 64, 20 by default) or no symbols.
- **The server makes the password** (`bragnan_vault::generate`) with the web app's rules: the
  platform CSPRNG, no look-alike characters, every class present, no modulo bias, shuffled. It
  is serialized once into a wiped buffer and sealed like any vault item.
- The item's address is the site, and it is tagged `created-by-bragnan`, so the person finds
  what the assistant saved in the vault.
- The result is a handle for `browser_act` on that site (ADR-0041): the model fills the sign-up
  form with `secret` and never sees the password.
- The same call run again (a retry after a crash) reuses the login it saved, found by the
  call's idempotency key in the item's metadata, instead of saving a second one.

## Consequences
- The assistant can sign up on a site and sign in later with the same login, without the model
  ever seeing the password.
- No ghost logins: a sign-up that fails removes its login (see the addendum below).

## Addendum (2026-12-12): pending logins and two-step keys
- **A new login is pending** until the request that saved it calls `confirm_credential` with
  the handle: `signed_up: true` keeps it, `false` removes it. The item's metadata names the
  request (`pending`, `pending_run`); no other request, and no other tool, can confirm or remove
  it (`bragnan_vault::created`). This tool is low risk: it only acts on what the same request
  just saved.
- **A login still pending when the request ends** stays in the vault with a "Not confirmed"
  badge; the person keeps it (saving the item clears the mark) or deletes it.
- **Two-step keys never reach the model.** The browser driver hides written-out keys and
  `otpauth://` addresses from page reads ("[two-step key]") and covers them in screenshots.
  `browser_act` `save_two_factor` with the new login's handle has the driver read the key on the
  login's own site and return it to the server only, which adds it to the pending login and
  marks it as having a code. The model then fills the confirmation code with `secret` field
  `totp`.
- Keys are recognized as 16 to 128 base32 characters in one case with a digit, in equal groups
  when split, so words are left alone; a key without any digit (about 4% of 16-character keys,
  far fewer for longer ones) is not recognized and would show in page reads.
- A key shown only as a QR code is read from the page's pictures: each square-ish picture, then
  the visible page (a code drawn as a background), decoded in the driver (jsQR, pure
  JavaScript). Only codes holding an `otpauth://` address with a secret count. Screenshots
  for the model are decoded before they leave the driver: each key code found is covered with
  a black box and the page captured again, until none is left; a full-page capture too long to
  decode is refused rather than sent unchecked. Recordings and the live view, which only the
  person sees, are not covered.
- Adding a key is limited to the pending login of the same request: setting up two-step
  sign-in on an existing account is the person's to do.

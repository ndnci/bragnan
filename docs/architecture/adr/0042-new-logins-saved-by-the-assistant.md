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
- A sign-up that fails leaves the login in the vault, tagged: the assistant says so, and the
  person deletes it there. Confirming the login only once the sign-up succeeds, and saving a
  two-step key a site shows during sign-up without it going through the model, come later.
